//! Media Remote Protocol over AirPlay 2: playback, now playing, buttons and volume.
//!
//! The AirPlay port is the one of the `_airplay._tcp` service (usually 7000).
//! Companion credentials work for AirPlay on recent tvOS versions.
//! Otherwise get credentials with [`pair`].
//!
//! ```no_run
//! # async fn run(credentials: ratv::Credentials) -> Result<(), ratv::Error> {
//! use ratv::mrp::{Button, Client, ClientOptions, Command};
//!
//! let addr = "192.168.1.20:7000".parse().unwrap();
//! let client = Client::connect(addr, &credentials, &ClientOptions::default()).await?;
//! let mut now_playing = client.now_playing();
//! client.press(Button::Select).await?;
//! client.command(Command::Pause).await?;
//! while now_playing.changed().await.is_ok() {
//!     println!("{:?}", now_playing.borrow().title);
//! }
//! # Ok(())
//! # }
//! ```

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
#[cfg(feature = "sensitive-logs")]
use ratv_mrp::Fields;
pub use ratv_mrp::hid::Button;
pub use ratv_mrp::proto::{AudioFormat, Command, ErrorCodes, LanguageOption};
pub use ratv_mrp::proto::{
    audio_tier::Enum as AudioTier, repeat_mode::Enum as RepeatMode,
    shuffle_mode::Enum as ShuffleMode,
};
pub use ratv_mrp::{
    Artwork, Chapter, ChapterJump, Envelope, LanguageType, MediaSubType, MediaType, NowPlaying,
    OutputDevice, Payload, PlaybackState, QueueItem, SubtitleState, Volume, VolumeCapabilities,
    chapter_index, cocoa_time, four_cc, language_index, listed, next_chapter_jump,
    next_chapter_start, position, previous_chapter_jump, previous_chapter_start, proto, same_rate,
    skip_interval, subtitle_state, system_time,
};
use ratv_mrp::{NowPlayingState, VolumeState, encode, encode_type, frames, messages, try_encode};
use tokio::io::AsyncReadExt;
use tokio::sync::{Notify, broadcast, oneshot, watch};
use tokio::time::Instant;
use tracing::{Instrument, Span};

use ratv_airplay::Channel;
use ratv_airplay::datastream::{self, DataStream};
use ratv_airplay::http::Message;
use ratv_airplay::rtsp::{self, Session};
use ratv_codec::opack::Encoder;
use ratv_hap::pair_setup::{self, ClientIdentity, NeedPin};
use tokio::net::TcpStream;

use crate::airplay::{self, Connections, Identity};
use crate::link::{self, Batches, CloseGuard, Link, LinkTx, Queued};
use crate::tcp::READ_CHUNK;
use crate::{Argument, Credentials, Error, log, mac, rng, tcp};
pub use crate::{ClientOptions, MacAddress, PairOptions};

/// Encoded messages that are not sent yet. Checked before each push, so the
/// outbox can be larger than this by one message. The button releases of
/// `press`, `double_tap`, `hold` and `ButtonHold`, also from their drop
/// guard, and the Siri release skip it. An up event from the public `button`
/// does not.
const MAX_OUTBOX: usize = 1 << 20;
/// The docs of `Client::messages` name this value.
const MESSAGE_CAPACITY: usize = 64;
const FEEDBACK_INTERVAL: Duration = Duration::from_secs(2);
/// The device answers each feedback request. When the first request sent
/// after the last control data is this old, the connection is dead.
const FEEDBACK_TIMEOUT: Duration = Duration::from_secs(10);

/// Longest wait of the first now playing value for the state that the
/// device sends at connect. Shorter than the default
/// [`ClientOptions::state_wait`](crate::ClientOptions::state_wait).
const FIRST_VALUE_WAIT: Duration = Duration::from_millis(500);

/// Voice packets kept until the device records: 30 s.
const MAX_PENDING: usize = 1500;
/// Bytes that encoded voice packets share: about 1.4 s of audio at the
/// voice bitrate of 24 kbit/s.
#[cfg(feature = "opus")]
const AUDIO_BUFFER: usize = 4096;
/// Siri listening to voice input, from [`Client::start_siri`].
///
/// Audio is kept until the device starts recording, then sent.
/// Siri is released when this is dropped, but call [`finish`](Self::finish)
/// to send the rest of the audio and to know whether the release failed.
/// It holds a [`Client`] clone, so dropping the other clones does not stop the connection.
#[must_use = "Siri stays active until `finish` is called or this is dropped"]
pub struct Siri {
    client: Client,
    /// Recording count when Siri was pressed.
    start: u32,
    recording: watch::Receiver<u32>,
    /// True after the device started recording.
    started: bool,
    /// True after kept audio was dropped because the device did not record.
    gave_up: bool,
    /// Packets kept until the device records.
    pending: VecDeque<Bytes>,
    #[cfg(feature = "opus")]
    /// Boxed because it is large.
    encoder: Option<Box<ratv_mrp::VoiceEncoder>>,
    #[cfg(feature = "opus")]
    /// Buffer that the packets of `encoder` share.
    audio: BytesMut,
    /// Sample number of the next packet.
    sample: u32,
    /// Voice message that each packet reuses, so a packet allocates nothing.
    /// Boxed because it is large.
    voice: Box<proto::SendVoiceInputMessage>,
    /// True while the button is held.
    held: bool,
    /// When [`Client::start_siri`] was called.
    begin: Instant,
    /// Audio bytes sent.
    bytes: usize,
    /// Times since `begin` when the first and the last packet were sent.
    sent: Option<(Duration, Duration)>,
}

/// Checks at compile time that [`Siri`] can move to another task.
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<Siri>();
};

impl Siri {
    /// Sends one Opus packet of 20 ms, 16 kHz, mono.
    /// Send one packet every 20 ms. A packet over 65535 bytes gives
    /// [`Error::InvalidArgument`], as over Companion. On a closed
    /// connection, fails with [`Error::Closed`]. After 30 s of audio kept
    /// while the device does not record, fails with
    /// [`Error::SiriNotRecording`].
    /// On [`Error::QueueFull`] the packet is kept and sent with the next
    /// call; do not send it again.
    /// Takes `Bytes`, not a slice as `companion::Siri::send`: the packet is
    /// kept without a copy.
    pub async fn send(&mut self, packet: impl Into<Bytes>) -> Result<(), Error> {
        let packet = packet.into();
        if packet.len() > usize::from(u16::MAX) {
            return Err(Error::InvalidArgument(Argument::PacketSize));
        }
        self.check_open()?;
        self.pending.push_back(packet);
        self.send_pending().await
    }

    /// Sends signed 16-bit, 16 kHz, mono PCM in chunks of any size.
    /// Do not mix with [`send`](Self::send). Fails with [`Error::Closed`] and
    /// [`Error::SiriNotRecording`] as [`send`](Self::send) does. When it fails
    /// with [`Error::SiriNotRecording`], the samples of a frame that is not
    /// full yet are dropped with the kept audio.
    /// On [`Error::QueueFull`] the audio is kept and sent with the next call;
    /// do not push it again.
    #[cfg(feature = "opus")]
    pub async fn push_pcm(&mut self, pcm: &[i16]) -> Result<(), Error> {
        self.check_open()?;
        let (pending, audio) = (&mut self.pending, &mut self.audio);
        self.encoder
            .get_or_insert_with(Box::default)
            .push(pcm, |p| keep_packet(pending, audio, p))?;
        self.send_pending().await
    }

    /// Sends the rest of the audio and releases Siri. The device then answers.
    ///
    /// Waits for the device to record if it has not started yet.
    /// Fails with [`Error::SiriNoAudio`] if no audio was sent, for example
    /// because none was given, and with [`Error::Closed`] on a closed
    /// connection. Fails with [`Error::SiriNotRecording`] if the device does
    /// not record within the timeout, or if a send already failed with it and
    /// no audio was kept or sent after that.
    /// Fails with [`Error::QueueFull`] if the outbox is full: the rest of the
    /// audio is not sent, and Siri is released.
    pub async fn finish(mut self) -> Result<(), Error> {
        #[cfg(feature = "opus")]
        if let Some(encoder) = &mut self.encoder {
            let (pending, audio) = (&mut self.pending, &mut self.audio);
            encoder.flush(|p| keep_packet(pending, audio, p))?;
        }
        if self.pending.is_empty() && self.sample == 0 {
            let result = self.client.release(Button::Siri).await;
            self.held = false;
            tracing::debug!(parent: &self.client.inner.span, elapsed = ?self.begin.elapsed(), "Siri released without audio");
            let err = if self.gave_up {
                Error::SiriNotRecording
            } else {
                Error::SiriNoAudio
            };
            return result.and(Err(err));
        }
        if !self.pending.is_empty() && !self.is_recording() {
            let (start, client) = (self.start, self.client.clone());
            let wait = self.recording.wait_for(|&n| n != start);
            match tokio::time::timeout(client.inner.timeout, wait).await {
                // `send_pending` sees the change.
                Ok(Ok(_)) => {}
                // The rest of the audio and the release were not sent.
                Ok(Err(_)) => return Err(Error::Closed),
                Err(_) => {
                    tracing::debug!(parent: &client.inner.span, elapsed = ?self.begin.elapsed(), "Siri did not start recording");
                    return Err(Error::SiriNotRecording);
                }
            }
        }
        self.send_pending().await?;
        let result = self.client.release(Button::Siri).await;
        self.held = false;
        tracing::debug!(
            parent: &self.client.inner.span,
            elapsed = ?self.begin.elapsed(),
            packets = self.sample / messages::VOICE_FRAMES,
            last_sample = self.sample.saturating_sub(messages::VOICE_FRAMES),
            bytes = self.bytes,
            first_sent = ?self.sent.map(|s| s.0),
            last_sent = ?self.sent.map(|s| s.1),
            "Siri released"
        );
        result
    }

    /// True once the device has started recording.
    fn is_recording(&mut self) -> bool {
        if !self.started && *self.recording.borrow() != self.start {
            self.started = true;
            tracing::debug!(parent: &self.client.inner.span, elapsed = ?self.begin.elapsed(), kept = self.pending.len(), "Siri recording");
        }
        self.started
    }

    /// Fails with `Closed` on a closed connection. Nothing is kept then.
    fn check_open(&mut self) -> Result<(), Error> {
        if self.client.is_connected() {
            return Ok(());
        }
        self.pending.clear();
        Err(Error::Closed)
    }

    /// Sends the kept packets if the device records.
    async fn send_pending(&mut self) -> Result<(), Error> {
        if !self.is_recording() {
            if self.pending.len() > MAX_PENDING {
                tracing::debug!(parent: &self.client.inner.span, "Siri did not start recording");
                self.pending.clear();
                // Also drops the samples of a frame that is not full yet.
                #[cfg(feature = "opus")]
                {
                    self.encoder = None;
                }
                self.gave_up = true;
                return Err(Error::SiriNotRecording);
            }
            return Ok(());
        }
        while let Some(packet) = self.pending.front() {
            let len = packet.len();
            refill_voice(&mut self.voice, packet.clone(), self.sample);
            let sent = self.client.send(&*self.voice).await;
            // Drops the packet, so the next packets can reuse the shared
            // buffer.
            clear_voice(&mut self.voice);
            sent?;
            let elapsed = self.begin.elapsed();
            if self.sample == 0 {
                #[cfg(feature = "sensitive-logs")]
                tracing::debug!(parent: &self.client.inner.span, ?elapsed, audio = len, fields = %VoiceFields(&self.voice), "first voice packet");
                #[cfg(not(feature = "sensitive-logs"))]
                tracing::debug!(parent: &self.client.inner.span, ?elapsed, audio = len, "first voice packet");
            }
            self.sent = Some((self.sent.map_or(elapsed, |s| s.0), elapsed));
            self.bytes += len;
            // Sent packets are not sent again.
            self.pending.pop_front();
            self.sample = self.sample.wrapping_add(messages::VOICE_FRAMES);
        }
        Ok(())
    }
}

/// Puts `packet` and its start sample into `msg`, a message from
/// [`messages::voice_input`]. Gives the same message as
/// `messages::voice_input(packet, start)` without an allocation. A message
/// without a buffer or time, or without exactly one packet description, is
/// replaced by a new one, which allocates.
fn refill_voice(msg: &mut proto::SendVoiceInputMessage, packet: Bytes, start: u32) {
    let len = u32::try_from(packet.len()).unwrap_or(u32::MAX);
    let parts = msg
        .data_block
        .as_mut()
        .and_then(|d| Some((d.buffer.as_mut()?, d.time.as_mut()?)));
    let Some((buffer, time)) = parts else {
        *msg = messages::voice_input(packet, start);
        return;
    };
    let [desc] = buffer.packet_descriptions.as_mut_slice() else {
        *msg = messages::voice_input(packet, start);
        return;
    };
    desc.data_byte_size = Some(len);
    buffer.maximum_packet_size = Some(len.into());
    buffer.contents = Some(packet);
    time.timestamp = Some(f64::from(start));
}

/// Drops the audio of a message from [`refill_voice`].
fn clear_voice(msg: &mut proto::SendVoiceInputMessage) {
    if let Some(b) = msg.data_block.as_mut().and_then(|d| d.buffer.as_mut()) {
        b.contents = None;
    }
}

/// Keeps an encoded packet in `audio`, which the kept packets share. Once
/// they are sent, the next packets reuse the buffer, so a packet needs no
/// allocation. A full buffer that kept packets still use is replaced by a
/// new one.
#[cfg(feature = "opus")]
fn keep_packet(pending: &mut VecDeque<Bytes>, audio: &mut BytesMut, packet: &[u8]) {
    if audio.capacity() < packet.len() {
        audio.reserve(AUDIO_BUFFER.max(packet.len()));
    }
    audio.extend_from_slice(packet);
    pending.push_back(audio.split().freeze());
}

/// Shows counts and flags, not the audio.
impl std::fmt::Debug for Siri {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Siri")
            .field("packets", &(self.sample / messages::VOICE_FRAMES))
            .field("bytes", &self.bytes)
            .field("kept", &self.pending.len())
            .field("held", &self.held)
            .field(
                "recording",
                &(self.started || *self.recording.borrow() != self.start),
            )
            .finish_non_exhaustive()
    }
}

impl Drop for Siri {
    fn drop(&mut self) {
        if self.held {
            tracing::debug!(parent: &self.client.inner.span, "Siri released on drop");
            let _ = self
                .client
                .queue(&Button::Siri.event(false), None, None, true);
        }
        let shared = &self.client.inner.shared;
        // Cleared first, so the next Siri never logs the time of this one.
        *shared
            .siri_begin
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        shared.siri_active.store(false, Ordering::Release);
    }
}

/// Name of a message type, for logs.
fn type_name(kind: i32) -> &'static str {
    proto::protocol_message::Type::try_from(kind).map_or("unknown", |t| t.as_str_name())
}

/// Logs a message received while Siri is active, to find messages that tvOS sends for voice input.
/// With the feature `sensitive-logs`, shows the payload fields; bytes that are
/// not text or messages are shown as length only.
fn log_siri_message(env: &Envelope, elapsed: Duration) {
    #[cfg(feature = "sensitive-logs")]
    tracing::debug!(
        kind = env.kind(),
        name = type_name(env.kind()),
        ?elapsed,
        error = ?env.error(),
        fields = %env.payload_bytes().map_or(Fields(&[]), |b| Fields(b)),
        "received during Siri"
    );
    #[cfg(not(feature = "sensitive-logs"))]
    tracing::debug!(
        kind = env.kind(),
        name = type_name(env.kind()),
        ?elapsed,
        error = ?env.error(),
        "received during Siri"
    );
}

/// Shows the fields of a payload, for logs. Encodes only when shown.
///
/// Do not use `tracing::enabled!` to skip the work: it is false when the
/// events go to the `log` crate.
#[cfg(feature = "sensitive-logs")]
struct PayloadFields<'a, P>(&'a P);

#[cfg(feature = "sensitive-logs")]
impl<P: Payload> core::fmt::Display for PayloadFields<'_, P> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        Fields(&self.0.encode_to_vec()).fmt(f)
    }
}

/// Shows the fields of a voice packet without the audio, for logs.
#[cfg(feature = "sensitive-logs")]
struct VoiceFields<'a>(&'a proto::SendVoiceInputMessage);

#[cfg(feature = "sensitive-logs")]
impl core::fmt::Display for VoiceFields<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let mut msg = self.0.clone();
        if let Some(b) = msg.data_block.as_mut().and_then(|d| d.buffer.as_mut()) {
            b.contents = None;
        }
        PayloadFields(&msg).fmt(f)
    }
}

/// Current item plus next items to request for [`NowPlaying::up_next`].
const QUEUE_LENGTH: i32 = 10;

/// AirPlay pairing that waits for the PIN shown on the device.
pub struct PinPrompt {
    span: Span,
    link: PairLink,
    state: NeedPin,
    options: PairOptions,
}

impl core::fmt::Debug for PinPrompt {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PinPrompt")
            .field("name", &self.options.name)
            .finish_non_exhaustive()
    }
}

/// Asks the AirPlay service at `addr` to show a PIN and starts pair-setup.
/// Complete it with [`PinPrompt::finish`].
///
/// Fails with [`Error::InvalidArgument`] if `options.timeout` is zero or
/// `options.name` has a control character.
pub async fn pair(addr: SocketAddr, options: &PairOptions) -> Result<PinPrompt, Error> {
    options.check()?;
    let span = log::session("airplay pairing", Some(addr));
    pair_inner(addr, options, span.clone())
        .instrument(span)
        .await
}

async fn pair_inner(
    addr: SocketAddr,
    options: &PairOptions,
    span: Span,
) -> Result<PinPrompt, Error> {
    let stream = tcp::connect(addr, options.timeout).await?;
    let local = stream.local_addr()?.ip();
    let mut link = PairLink {
        stream,
        channel: Channel::new(),
        session: Session::new(local, rng::u32(), rng::u64(), rng::u32()),
        timeout: options.timeout,
    };
    let name = Some(options.name.as_str());
    link.session.pair_pin_start(&mut link.channel, name);
    link.receive().await?;
    let (m1, state) = pair_setup::start(false);
    let m2 = link.step(&m1, name).await?;
    tracing::debug!("waiting for PIN");
    Ok(PinPrompt {
        span,
        link,
        state: state.handle_m2(&m2.body())?,
        options: options.clone(),
    })
}

impl PinPrompt {
    /// Completes pairing with the PIN shown on the device.
    /// Fails with [`Error::InvalidArgument`] and sends nothing if `pin` is
    /// empty or has a character that is not a digit from 0 to 9. The prompt
    /// is used up then, so pairing must start again.
    /// Check the PIN with [`is_valid_pin`](crate::is_valid_pin) first.
    pub async fn finish(self, pin: &str) -> Result<Credentials, Error> {
        let span = self.span.clone();
        self.finish_inner(pin).instrument(span).await
    }

    async fn finish_inner(self, pin: &str) -> Result<Credentials, Error> {
        crate::check_pin(pin)?;
        let Self {
            span: _,
            mut link,
            state,
            options,
        } = self;
        let name = Some(options.name.as_str());
        let client_id = options.client_id.clone().unwrap_or_else(rng::uuid);
        // pyatv sends only the name here; Companion sends more device info.
        let mut metadata = Vec::with_capacity(16 + options.name.len());
        Encoder::new(&mut metadata).dict(1, |e| {
            e.str("name").str(&options.name);
        });
        let mut rng = rng::os();
        let (m3, state) = state.submit_pin(pin, &mut rng)?;
        let m4 = link.step(&m3, name).await?;
        let verified = state.handle_m4(&m4.body())?;
        tracing::debug!("PIN accepted");
        let identity = ClientIdentity {
            id: client_id.as_bytes(),
            metadata: Some(&metadata),
        };
        let (m5, state) = verified.exchange(identity, &mut rng);
        let m6 = link.step(&m5, name).await?;
        let credentials = state.handle_m6(&m6.body())?;
        tracing::debug!("paired");
        Ok(credentials)
    }
}

/// HTTP connection used for pairing.
struct PairLink {
    stream: TcpStream,
    channel: Channel,
    session: Session,
    timeout: Duration,
}

impl PairLink {
    async fn step(&mut self, tlv: &[u8], client_name: Option<&str>) -> Result<Message, Error> {
        self.session.pair_setup(&mut self.channel, tlv, client_name);
        self.receive().await
    }

    async fn receive(&mut self) -> Result<Message, Error> {
        let resp = tokio::time::timeout(
            self.timeout,
            // The step limit also covers the write.
            airplay::exchange(&mut self.stream, &mut self.channel, self.timeout),
        )
        .await??;
        rtsp::check(&resp)?;
        Ok(resp)
    }
}

/// Connected MRP session.
///
/// A background task owns the three AirPlay connections. Clones share the
/// session. When the last clone is dropped, the task ends the session on the
/// device and closes the connections as [`Client::close`] does, in the
/// background, within 1 s, while the runtime runs. `close` waits for the
/// close. The task also stops when the device disconnects or does not answer
/// feedback requests. A [`Siri`] and a [`ButtonHold`] hold a clone, so
/// dropping the other clones does not stop the connection.
#[derive(Debug, Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    shared: Arc<Shared>,
    link: Link,
    /// Owned by the task, so receivers close when it ends.
    messages: broadcast::WeakSender<Envelope>,
    now_playing: watch::Receiver<NowPlaying>,
    volume: watch::Receiver<Volume>,
    /// Number of times the device started recording voice input.
    recording: watch::Receiver<u32>,
    device: proto::DeviceInfoMessage,
    next_id: AtomicU32,
    timeout: Duration,
    /// Voice input device id, registered on first use of Siri.
    voice_device: tokio::sync::OnceCell<i32>,
    /// When the session was set up.
    #[cfg(feature = "companion")]
    connected_at: Instant,
    span: Span,
}

impl Drop for Inner {
    /// Tells the task to end the session and close the connections. The task
    /// is not aborted, so that it can close them cleanly, which takes up to
    /// [`link::CLOSE_LIMIT`].
    fn drop(&mut self) {
        self.shared.outbox().dropped = true;
        self.shared.wake.notify_one();
        self.shared.dropped.notify_one();
    }
}

/// Written by clients, read by the background task.
#[derive(Debug, Default)]
struct Shared {
    outbox: Mutex<Outbox>,
    wake: Notify,
    /// Notified when the last client is dropped, see [`link::run_until_dropped`].
    dropped: Notify,
    /// True while a [`Siri`] exists.
    siri_active: AtomicBool,
    /// When the active [`Siri`] began.
    siri_begin: Mutex<Option<Instant>>,
    /// Output device UID for volume messages, from the last device info.
    /// Written at connect and by the task, read by clients.
    output_uid: Mutex<Option<String>>,
}

#[derive(Default)]
struct Outbox {
    /// Encoded messages to send.
    buf: BytesMut,
    /// Counts how often the task took the buffer, and tracks removed messages.
    batches: Batches,
    /// Requests that wait for a response, by identifier.
    pending: Vec<(u32, oneshot::Sender<Envelope>)>,
    /// Set by `close`.
    close: Option<oneshot::Sender<()>>,
    /// Set when the last client is dropped. The task then closes as for `close`.
    dropped: bool,
}

/// Shows lengths and flags only: the buffer can hold text input and audio.
impl core::fmt::Debug for Outbox {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Outbox")
            .field("buf_len", &self.buf.len())
            .field("pending", &self.pending.len())
            .field("close", &self.close.is_some())
            .field("dropped", &self.dropped)
            .finish_non_exhaustive()
    }
}

impl Outbox {
    /// Removes a message if the task has not taken it. True if removed.
    fn remove(&mut self, queued: Queued) -> bool {
        let len = self.batches.remove(queued, &mut self.buf);
        if let Some(len) = len {
            self.buf.truncate(len);
        }
        len.is_some()
    }
}

impl Shared {
    /// Locks the outbox. A panic while locked cannot leave it invalid.
    fn outbox(&self) -> MutexGuard<'_, Outbox> {
        self.outbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Time since the active [`Siri`] began, or `None` without one.
    fn siri_elapsed(&self) -> Option<Duration> {
        if !self.siri_active.load(Ordering::Acquire) {
            return None;
        }
        let begin = *self
            .siri_begin
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        begin.map(|b| b.elapsed())
    }

    /// Stores the output device UID if it differs from the stored one.
    /// True if it differed.
    fn set_output_uid(&self, uid: Option<&str>) -> bool {
        {
            let mut cur = self
                .output_uid
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if cur.as_deref() == uid {
                return false;
            }
            match (cur.as_mut(), uid) {
                // Keeps the buffer of the stored UID.
                (Some(cur), Some(uid)) => uid.clone_into(cur),
                _ => *cur = uid.map(str::to_owned),
            }
        }
        // Logged after the lock is released.
        tracing::debug!("output device UID changed");
        true
    }
}

/// Encodes the volume queries for the output device `uid`. The replies
/// update the volume state.
fn encode_volume_queries(uid: &str, out: &mut BytesMut) {
    encode(&messages::get_volume(uid), Some("3"), out);
    encode(&messages::get_volume_muted(uid), Some("4"), out);
    encode(
        &messages::get_volume_control_capabilities(uid),
        Some("5"),
        out,
    );
}

/// Formats a request identifier without allocating.
fn id_str(mut n: u32, buf: &mut [u8; 10]) -> &str {
    let mut i = buf.len();
    loop {
        i -= 1;
        // A digit, so the cast is exact.
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    std::str::from_utf8(&buf[i..]).expect("ASCII digits")
}

impl Client {
    /// Connects to the AirPlay service at `addr` and starts an MRP session.
    /// Fails with [`Error::InvalidArgument`] if `options` has a time limit of zero.
    /// If this future is dropped before it ends, the open connections close at
    /// once, without TEARDOWN.
    pub async fn connect(
        addr: SocketAddr,
        credentials: &Credentials,
        options: &ClientOptions,
    ) -> Result<Self, Error> {
        options.check()?;
        let span = log::session("mrp", Some(addr));
        options
            .connect_with_retry(|step| Self::start(addr, credentials, options, step, span.clone()))
            .instrument(span.clone())
            .await
    }

    /// `step` is the time to wait for each connect step.
    async fn start(
        addr: SocketAddr,
        credentials: &Credentials,
        options: &ClientOptions,
        step: Duration,
        span: Span,
    ) -> Result<Self, Error> {
        tracing::debug!("connecting");
        let mut device_id = [0; mac::TEXT_LEN];
        let identity = Identity {
            name: &options.name,
            model: &options.model,
            os_version: &options.os_version,
            os_build: &options.os_build,
            device_id: options.device_id_for(credentials).encode(&mut device_id),
        };
        let mut conns =
            airplay::connect(addr, credentials, &identity, step, options.write_timeout).await?;

        // DEVICE_INFO must be answered before anything else is sent.
        let unique = options
            .unique_identifier
            .clone()
            .unwrap_or_else(|| rng::stable_uuid(credentials.client_id()));
        let mut out = BytesMut::new();
        let info = messages::device_info(&messages::ClientInfo {
            unique_identifier: &unique,
            name: &options.name,
            system_build_version: &options.os_build,
        });
        encode(&info, Some("0"), &mut out);
        conns.stream.send(&out);
        let (np_tx, now_playing) = watch::channel(NowPlaying::default());
        let (volume_tx, volume) = watch::channel(Volume::default());
        let (recording_tx, recording) = watch::channel(0);
        let mut state = State::new(np_tx, volume_tx, recording_tx);
        let device = tokio::time::timeout(step, wait_device_info(&mut conns, &mut state))
            .await
            .map_err(Error::from)
            .and_then(|r| r);
        let device = match device {
            Ok(d) => d,
            Err(err) => {
                // A device that does not answer would only delay the new try.
                if !err.is_stall() {
                    conns.teardown().await;
                }
                return Err(err);
            }
        };

        tracing::debug!(
            model = device.model_id.as_deref(),
            build = device.system_build_version.as_deref(),
            "device info received"
        );
        let shared = Arc::new(Shared::default());
        shared.set_output_uid(state.volume.output_device_uid());

        // The device ignores CLIENT_UPDATES_CONFIG without an identifier.
        out.clear();
        encode(&messages::connected(), None, &mut out);
        encode(
            &messages::client_updates_config(),
            Some(UPDATES_ID),
            &mut out,
        );
        encode_type(
            proto::protocol_message::Type::GetKeyboardSessionMessage,
            Some("2"),
            &mut out,
        );
        // Initial volume.
        if let Some(uid) = state.volume.output_device_uid() {
            encode_volume_queries(uid, &mut out);
        }
        conns.stream.send(&out);

        let (link_tx, link) = Link::new();
        let (messages, _) = broadcast::channel(MESSAGE_CAPACITY);
        state.publish();
        tokio::spawn(
            run(conns, shared.clone(), link_tx, messages.clone(), state).instrument(span.clone()),
        );
        tracing::debug!("connected");
        let inner = Inner {
            shared,
            link,
            messages: messages.downgrade(),
            now_playing,
            volume,
            recording,
            device,
            next_id: AtomicU32::new(6),
            voice_device: tokio::sync::OnceCell::new(),
            #[cfg(feature = "companion")]
            connected_at: Instant::now(),
            timeout: options.timeout,
            span,
        };
        Ok(Self {
            inner: Arc::new(inner),
        })
    }

    /// True if the first [`now_playing`](Self::now_playing) value was sent,
    /// so it holds data from the device.
    #[cfg(feature = "companion")]
    pub(crate) fn now_playing_sent(&self) -> bool {
        self.inner.now_playing.has_changed().unwrap_or(false)
    }

    /// When the session was set up, at the end of [`connect`](Self::connect).
    #[cfg(feature = "companion")]
    pub(crate) fn connected_at(&self) -> Instant {
        self.inner.connected_at
    }

    /// Device info from the connection handshake.
    #[must_use]
    pub fn device_info(&self) -> &proto::DeviceInfoMessage {
        &self.inner.device
    }

    /// UID of the device itself in output device lists, for example in
    /// [`Volume::outputs`]. See [`ratv_mrp::own_output_uid`]. For volume
    /// messages the device uses the group UID instead when it is in a group.
    #[must_use]
    pub fn own_output_uid(&self) -> Option<&str> {
        ratv_mrp::own_output_uid(&self.inner.device)
    }

    /// What the device plays. Updated by the background task. After the
    /// connection closes, the receiver keeps the last value and closes.
    ///
    /// The value is empty until the state that the device sends at connect
    /// is complete, usually well below 0.1 s after connect, at most about
    /// 0.5 s. The first value counts as a change, also when it is empty
    /// because nothing plays. To wait for it, call `changed()` on a receiver
    /// from this call.
    #[must_use]
    pub fn now_playing(&self) -> watch::Receiver<NowPlaying> {
        self.inner.now_playing.clone()
    }

    /// Asks the device for the current item of the active player. Use it to
    /// check that the connection still works, for example after the host was
    /// asleep. Unless the device answered with an error,
    /// [`now_playing`](Self::now_playing) has the answer when this returns.
    /// Before the first value is sent (see `now_playing`), the answer can
    /// come up to about 0.5 s later.
    /// An answer without an item clears the item.
    ///
    /// The values are what the device reports. With a paused app in the
    /// background, now playing can keep the paused item while the Home Screen
    /// is in front.
    ///
    /// Fails like [`request`](Self::request), for example with
    /// [`Error::Closed`] or [`Error::NoAnswer`]. An error answer counts as
    /// success, because the device answered.
    pub async fn refresh(&self) -> Result<(), Error> {
        match self.request(&messages::playback_queue_item()).await {
            Err(err) if err.is_rejected() => Ok(()),
            result => result.map(drop),
        }
    }

    /// Volume and mute state. Updated by the background task. After the
    /// connection closes, the receiver keeps the last value and closes.
    ///
    /// When the output device UID changes to another UID, for example when
    /// the device joins or leaves a group, the task asks the device for the
    /// volume again.
    /// Until the answer arrives, the level, mute state and capabilities are
    /// those of the old output device.
    #[must_use]
    pub fn volume(&self) -> watch::Receiver<Volume> {
        self.inner.volume.clone()
    }

    /// Received MRP messages. The receiver gets only messages sent after this
    /// call. Call it right after connect to miss as few as possible.
    ///
    /// A receiver that reads too slowly misses old messages and gets
    /// `RecvError::Lagged`. For state, use [`now_playing`](Self::now_playing)
    /// and [`volume`](Self::volume): they always have the latest value.
    /// The receiver closes when the connection closes.
    ///
    /// An [`Envelope`] shares memory with the read buffer it came from. Each
    /// `Envelope` you keep, and each unread message (up to 64), keeps that
    /// memory in use. Drop the receiver when you no longer read from it.
    #[must_use]
    pub fn messages(&self) -> broadcast::Receiver<Envelope> {
        crate::subscribe(&self.inner.messages)
    }

    /// True until the connection closes.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.inner.link.is_open()
    }

    /// Waits until the connection closes. Returns the error that closed it,
    /// or `None` after [`close`](Self::close). After `close`, a write error
    /// or [`Error::NoAnswer`] can still be returned when the device did not
    /// read, or [`Error::Disconnected`] when the device closed the
    /// connection first. Returns at once when the connection is already
    /// closed.
    pub async fn closed(&self) -> Option<Arc<Error>> {
        self.inner.link.closed().await
    }

    /// Encodes `msg` into the outbox and wakes the background task.
    /// Registers `reply` for the response to `id`. A `release` skips the
    /// outbox size limit. A message over 4 MiB after encoding fails with
    /// [`Error::InvalidArgument`] and is not queued.
    fn queue<P: Payload>(
        &self,
        msg: &P,
        id: Option<u32>,
        reply: Option<oneshot::Sender<Envelope>>,
        release: bool,
    ) -> Result<Queued, Error> {
        let mut buf = [0; 10];
        let id_text = id.map(|n| id_str(n, &mut buf));
        // Voice packets are logged by `Siri`.
        if P::TYPE != proto::SendVoiceInputMessage::TYPE
            && let Some(elapsed) = self.inner.shared.siri_elapsed()
        {
            #[cfg(feature = "sensitive-logs")]
            tracing::debug!(parent: &self.inner.span, kind = P::TYPE, name = type_name(P::TYPE), ?elapsed, fields = %PayloadFields(msg), "sent during Siri");
            #[cfg(not(feature = "sensitive-logs"))]
            tracing::debug!(parent: &self.inner.span, kind = P::TYPE, name = type_name(P::TYPE), ?elapsed, "sent during Siri");
        }
        let queued = {
            let mut out = self.inner.shared.outbox();
            // Checked while locked: the task clears `pending` after the link closes.
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            let start = out.buf.len();
            if !release && start > MAX_OUTBOX {
                return Err(Error::QueueFull);
            }
            try_encode(msg, id_text, datastream::MAX_MESSAGE_LEN, &mut out.buf)
                .map_err(|_| Error::InvalidArgument(Argument::MessageSize))?;
            if let (Some(id), Some(reply)) = (id, reply) {
                out.pending.retain(|(_, tx)| !tx.is_closed());
                out.pending.push((id, reply));
            }
            out.batches.queued(start, out.buf.len())
        };
        self.inner.shared.wake.notify_one();
        Ok(queued)
    }

    /// Sends a message and waits for the response with the same identifier.
    /// Device errors are returned as `Err`.
    /// The message types are in [`proto`]. Read the response with
    /// [`Envelope::payload`].
    ///
    /// Fails with [`Error::Closed`] if the connection was closed before the
    /// request was sent, with [`Error::QueueFull`] if the outbox is full, and
    /// with [`Error::SendTimeout`] if the request was still in the outbox
    /// after the time limit.
    /// All three mean that it was not sent, see [`Error::is_not_sent`].
    /// A request over 4 MiB after encoding fails with
    /// [`Error::InvalidArgument`] ([`Error::is_too_large`]) and is not sent
    /// either.
    /// Fails with [`Error::NoAnswer`] if the request left the outbox but got
    /// no answer in time; it may still be in the write, or it may have been
    /// sent. Fails with [`Error::Disconnected`] if the connection closed after
    /// the request left the outbox; then it may have been sent.
    /// If the returned future is dropped, the request may still be sent.
    pub async fn request<P: Payload>(&self, msg: &P) -> Result<Envelope, Error> {
        let n = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        tracing::trace!(parent: &self.inner.span, kind = P::TYPE, id = n, "request");
        let start = std::time::Instant::now();
        let (tx, rx) = oneshot::channel();
        let queued = self.queue(msg, Some(n), Some(tx), false)?;
        let Ok(env) = tokio::time::timeout(self.inner.timeout, rx).await else {
            let removed = self.inner.shared.outbox().remove(queued);
            tracing::debug!(parent: &self.inner.span, kind = P::TYPE, id = n, removed, "request timed out");
            let name = proto::protocol_message::Type::try_from(P::TYPE)
                .map_or("MRP request", |t| t.as_str_name());
            return Err(if removed {
                Error::SendTimeout(name)
            } else {
                Error::NoAnswer(name)
            });
        };
        let Ok(env) = env else {
            // The connection closed. A message that is still queued was not sent.
            let removed = self.inner.shared.outbox().remove(queued);
            return Err(if removed {
                Error::Closed
            } else {
                Error::Disconnected
            });
        };
        let elapsed = start.elapsed();
        if let Some(err) = env.error() {
            tracing::debug!(parent: &self.inner.span, kind = P::TYPE, id = n, ?elapsed, %err, "request failed");
            return Err(err.into());
        }
        tracing::trace!(parent: &self.inner.span, kind = P::TYPE, id = n, ?elapsed, "response");
        Ok(env)
    }

    /// Sends a message without waiting for a response. `Ok` only means that
    /// the message was queued. Fails with [`Error::Closed`],
    /// [`Error::QueueFull`], or [`Error::InvalidArgument`] for a message over
    /// 4 MiB after encoding ([`Error::is_too_large`]); then it was not sent.
    // Async, so waiting for queue space can be added without an API change.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    pub async fn send<P: Payload>(&self, msg: &P) -> Result<(), Error> {
        tracing::trace!(parent: &self.inner.span, kind = P::TYPE, "send");
        self.queue(msg, None, None, false).map(drop)
    }

    /// Sends a button up event. Skips the outbox size limit, so a held
    /// button is released also when the outbox is full.
    // Async like `send`.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    async fn release(&self, button: Button) -> Result<(), Error> {
        let msg = button.event(false);
        tracing::trace!(parent: &self.inner.span, kind = proto::SendButtonEventMessage::TYPE, "release");
        self.queue(&msg, None, None, true).map(drop)
    }

    /// Holds Siri. Send the audio with [`Siri::send`] or `Siri::push_pcm`
    /// (feature `opus`), then release Siri with [`Siri::finish`].
    ///
    /// Returns right after the press. Audio is kept until the device records,
    /// because audio sent before is lost. Sending fails with
    /// [`Error::SiriNotRecording`] after 30 s of kept audio, and
    /// [`Siri::finish`] fails with it after the timeout, or at once after a
    /// send failed with it. On a closed
    /// connection, this call and sending fail with [`Error::Closed`].
    /// The device does not record when Siri is off in its settings.
    /// tvOS 27.2 and 27.2.1 record but do not hear the audio; tvOS 26.6.1
    /// and 27.3 hear it.
    /// Registers a voice input device on first use.
    /// Fails with [`Error::SiriActive`] while another [`Siri`] exists.
    pub async fn start_siri(&self) -> Result<Siri, Error> {
        // A `Siri` kept over a close would give `SiriActive`.
        if !self.is_connected() {
            return Err(Error::Closed);
        }
        if self.inner.shared.siri_active.swap(true, Ordering::AcqRel) {
            return Err(Error::SiriActive);
        }
        let begin = Instant::now();
        *self
            .inner
            .shared
            .siri_begin
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(begin);
        let recording = self.inner.recording.clone();
        let start = *recording.borrow();
        // Releases the button and the flag if a step fails or the future is dropped.
        let mut siri = Siri {
            client: self.clone(),
            start,
            recording,
            started: false,
            gave_up: false,
            pending: VecDeque::new(),
            #[cfg(feature = "opus")]
            encoder: None,
            #[cfg(feature = "opus")]
            audio: BytesMut::new(),
            sample: 0,
            voice: Box::new(messages::voice_input(Bytes::new(), 0)),
            held: false,
            begin,
            bytes: 0,
            sent: None,
        };
        let device = self.voice_device().await?;
        self.button(Button::Siri, true).await?;
        siri.held = true;
        tracing::debug!(parent: &self.inner.span, elapsed = ?begin.elapsed(), device, "Siri pressed");
        Ok(siri)
    }

    async fn voice_device(&self) -> Result<i32, Error> {
        self.inner.voice_device
            .get_or_try_init(|| async {
                let env = self.request(&messages::register_voice_input()).await?;
                let reply: proto::RegisterVoiceInputDeviceResponseMessage = env.payload()?;
                match reply.error_code.unwrap_or(0) {
                    0 => {
                        let id = reply.device_id.unwrap_or(0);
                        tracing::debug!(parent: &self.inner.span, id, "voice input device registered");
                        Ok(id)
                    }
                    code => Err(ratv_mrp::Error::Device {
                        code,
                        description: "voice input registration failed".into(),
                    }
                    .into()),
                }
            })
            .await
            .copied()
    }

    /// Sends a button down or up event.
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn button(&self, button: Button, down: bool) -> Result<(), Error> {
        self.send(&button.event(down)).await
    }

    /// Presses and releases a button.
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn press(&self, button: Button) -> Result<(), Error> {
        // The release is queued also if the future is dropped. `send` does
        // not wait today, but may wait in a later version.
        self.button_down(button).await?.release().await
    }

    /// Presses a button and keeps it down until the returned
    /// [`ButtonHold`] is released or dropped. If the press was not sent
    /// ([`Error::is_not_sent`]), no release is sent either. If the returned
    /// future is dropped, the release is queued.
    /// The device does not answer, so `Ok` only means that the press was queued.
    pub async fn button_down(&self, button: Button) -> Result<ButtonHold, Error> {
        let mut hold = ButtonHold {
            client: self.clone(),
            button,
            armed: true,
        };
        if let Err(err) = self.button(button, true).await {
            if err.is_not_sent() {
                hold.armed = false;
            }
            return Err(err);
        }
        Ok(hold)
    }

    /// Presses and releases a button two times fast.
    /// The device does not answer, so `Ok` only means that the message was queued.
    /// When it fails, the first click can still be sent, also with an error
    /// where [`Error::is_not_sent`] is true.
    pub async fn double_tap(&self, button: Button) -> Result<(), Error> {
        self.press(button).await?;
        self.press(button).await
    }

    /// Holds a button for `duration`. The button is released also if the
    /// returned future is dropped.
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn hold(&self, button: Button, duration: Duration) -> Result<(), Error> {
        let held = self.button_down(button).await?;
        tokio::time::sleep(duration).await;
        held.release().await
    }

    /// Sends a playback command, for example [`Command::Play`].
    pub async fn command(&self, command: Command) -> Result<(), Error> {
        self.run_command(&messages::command(command)).await
    }

    /// Seeks to `position` seconds. A position that is not finite gives
    /// [`Error::InvalidArgument`].
    pub async fn seek(&self, position: f64) -> Result<(), Error> {
        let position = crate::finite(position, Argument::Position)?;
        self.run_command(&messages::seek(position)).await
    }

    /// Skips `seconds` forward, or backward if negative. A value that is not
    /// finite as `f32` gives [`Error::InvalidArgument`].
    pub async fn skip(&self, seconds: f64) -> Result<(), Error> {
        // The protocol field is a float.
        #[allow(clippy::cast_possible_truncation)]
        let seconds = seconds as f32;
        crate::finite(f64::from(seconds), Argument::Seconds)?;
        self.run_command(&messages::skip(seconds)).await
    }

    /// Sets the shuffle mode.
    pub async fn set_shuffle(&self, mode: ShuffleMode) -> Result<(), Error> {
        self.run_command(&messages::shuffle(mode)).await
    }

    /// Sets the repeat mode.
    pub async fn set_repeat(&self, mode: RepeatMode) -> Result<(), Error> {
        self.run_command(&messages::repeat(mode)).await
    }

    async fn run_command(&self, msg: &proto::SendCommandMessage) -> Result<(), Error> {
        let env = self.request(msg).await?;
        let Ok(result) = env.payload::<proto::SendCommandResultMessage>() else {
            tracing::debug!(parent: &self.inner.span, kind = env.kind(), "command reply without a result");
            return Ok(());
        };
        let send_error = result.send_error.unwrap_or(0);
        let handler_status = result.handler_return_status.unwrap_or(0);
        if send_error == 0 && handler_status == 0 {
            Ok(())
        } else {
            Err(Error::CommandFailed {
                send_error,
                handler_status,
            })
        }
    }

    /// Requests the image of the current item in about this size in pixels.
    /// A size of 0 keeps the aspect ratio. [`NowPlaying::artwork_url_sized`] has
    /// another rule for 0.
    /// `None` if the item has no image.
    ///
    /// Right after connect the device may not answer with an image yet.
    /// Wait until [`NowPlaying::artwork_id`] is set, and fetch again when it changes.
    ///
    /// When no app plays, the device can answer with
    /// [`ErrorCodes::CouldNotFindNowPlayingClient`], see
    /// [`Error::mrp_device_code`].
    pub async fn artwork(&self, width: u32, height: u32) -> Result<Option<Artwork>, Error> {
        // The device keeps the aspect ratio for -1.
        let size = |v: u32| if v == 0 { -1.0 } else { f64::from(v) };
        let env = self
            .request(&messages::playback_queue_request(size(width), size(height)))
            .await?;
        Ok(ratv_mrp::artwork(&env)?)
    }

    /// Sets the volume of the device, 0.0 to 1.0. Fails with
    /// [`Error::VolumeNotAvailable`] if [`Volume::available`] is false. NaN
    /// gives [`Error::InvalidArgument`]; other values are limited to 0.0 to
    /// 1.0. On a closed connection, fails with [`Error::Closed`].
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn set_volume(&self, volume: f32) -> Result<(), Error> {
        let volume = crate::volume_level(volume)?;
        self.check_volume()?;
        let msg = self.with_output_uid(|uid| messages::set_volume(volume, uid))?;
        self.send(&msg).await
    }

    /// Fails if the device cannot change the volume, see [`Volume::available`].
    fn check_volume(&self) -> Result<(), Error> {
        // The last value of a closed connection would give `VolumeNotAvailable`.
        if !self.is_connected() {
            return Err(Error::Closed);
        }
        if self.inner.volume.borrow().available == Some(false) {
            return Err(Error::VolumeNotAvailable);
        }
        Ok(())
    }

    /// Mutes or unmutes the device. Fails with [`Error::VolumeNotAvailable`]
    /// if [`Volume::available`] is false, and with [`Error::Closed`] on a
    /// closed connection.
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn set_muted(&self, muted: bool) -> Result<(), Error> {
        self.check_volume()?;
        let msg = self.with_output_uid(|uid| messages::set_volume_muted(muted, uid))?;
        self.send(&msg).await
    }

    /// Sets the playback rate, 1.0 is normal speed.
    /// Rates the app lists are in [`NowPlaying::supported_rates`], normal speeds in
    /// [`NowPlaying::playback_speeds`]. Apps handle other rates in their own way:
    /// the Apple TV app changes its scan speed, and Apple Podcasts skips to the
    /// next episode. So a rate that is not finite gives
    /// [`Error::InvalidArgument`], and a rate that [`NowPlaying::accepts_rate`]
    /// does not accept gives [`Error::NotListed`] with
    /// [`Command::ChangePlaybackRate`]. Neither is sent. A rate close to a listed
    /// rate sends the listed rate, see [`NowPlaying::listed_rate`]. To get
    /// back to normal speed after a scan, send [`Command::Play`]. Right after
    /// connect, wait until [`NowPlaying::commands`] is filled. On a closed
    /// connection, fails with [`Error::Closed`].
    pub async fn set_playback_rate(&self, rate: f32) -> Result<(), Error> {
        crate::finite(f64::from(rate), Argument::Rate)?;
        // The last value of a closed connection would give `NotListed`.
        if !self.is_connected() {
            return Err(Error::Closed);
        }
        let rate = self
            .inner
            .now_playing
            .borrow()
            .listed_rate(rate)
            .ok_or(Error::NotListed(Command::ChangePlaybackRate))?;
        self.run_command(&messages::playback_rate(rate)).await
    }

    /// Rates the current item. The range is in [`NowPlaying::rating_range`].
    /// A rating that is not finite gives [`Error::InvalidArgument`].
    pub async fn set_rating(&self, rating: f32) -> Result<(), Error> {
        crate::finite(f64::from(rating), Argument::Rating)?;
        self.run_command(&messages::rate_track(rating)).await
    }

    /// Likes the current item, or removes the like. See [`NowPlaying::liked`].
    pub async fn set_liked(&self, liked: bool) -> Result<(), Error> {
        self.run_command(&messages::like_track(liked)).await
    }

    /// Dislikes the current item, or removes the dislike. See [`NowPlaying::disliked`].
    pub async fn set_disliked(&self, disliked: bool) -> Result<(), Error> {
        self.run_command(&messages::dislike_track(disliked)).await
    }

    /// Turns on an audio or subtitle language from [`NowPlaying::audio_languages`]
    /// or [`NowPlaying::subtitle_languages`].
    pub async fn enable_language(&self, option: &LanguageOption) -> Result<(), Error> {
        self.run_command(&messages::enable_language(option)).await
    }

    /// Turns off a language. To turn off subtitles, use [`disable_subtitles`](Self::disable_subtitles),
    /// which also works when subtitles are automatic.
    pub async fn disable_language(&self, option: &LanguageOption) -> Result<(), Error> {
        self.run_command(&messages::disable_language(option)).await
    }

    /// Turns off subtitles.
    pub async fn disable_subtitles(&self) -> Result<(), Error> {
        // With only the type, the device can show another subtitle track instead.
        let msg = {
            let np = self.inner.now_playing.borrow();
            match np.subtitle_language.as_ref() {
                Some(o) if !np.subtitles_auto() => messages::disable_language(o),
                _ => messages::disable_subtitles(),
            }
        };
        self.run_command(&msg).await
    }

    /// Plays `NowPlaying::up_next[index]`.
    pub async fn play_queue_item(&self, index: usize) -> Result<(), Error> {
        let offset = i32::try_from(index).map_or(i32::MAX, |i| i.saturating_add(1));
        self.run_command(&messages::play_queue_offset(offset)).await
    }

    /// Sets the volume, 0.0 to 1.0, of one output device. UIDs are in [`Volume::outputs`].
    /// NaN gives [`Error::InvalidArgument`]; other values are limited to 0.0 to 1.0.
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn set_output_volume(&self, uid: &str, volume: f32) -> Result<(), Error> {
        let volume = crate::volume_level(volume)?;
        self.send(&messages::set_volume(volume, uid)).await
    }

    /// Adds AirPlay output devices, for example `HomePods`, to the group.
    /// The new list arrives in [`Volume::outputs`]. A UID is the one in
    /// [`Volume::outputs`], or `discovery::Device::output_uid` of a device
    /// that is not in the group.
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn add_outputs(&self, uids: &[&str]) -> Result<(), Error> {
        self.send(&messages::add_output_devices(uids)).await
    }

    /// Removes AirPlay output devices from the group. UIDs are in
    /// [`Volume::outputs`].
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn remove_outputs(&self, uids: &[&str]) -> Result<(), Error> {
        self.send(&messages::remove_output_devices(uids)).await
    }

    /// Replaces the output devices of the group. UIDs are as in
    /// [`add_outputs`](Self::add_outputs).
    /// The device does not answer, so `Ok` only means that the message was queued.
    pub async fn set_outputs(&self, uids: &[&str]) -> Result<(), Error> {
        self.send(&messages::set_output_devices(uids)).await
    }

    /// Calls `f` with the current output device UID. The lock is not held
    /// after this returns.
    fn with_output_uid<T>(&self, f: impl FnOnce(&str) -> T) -> Result<T, Error> {
        self.inner
            .shared
            .output_uid
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_deref()
            .map(f)
            .ok_or(Error::Protocol("device has no output device UID"))
    }

    /// Ends the session and closes the connections of all clones. Always
    /// returns `Ok`, at once when the connection is already closed. An error
    /// while closing is returned by [`closed`](Self::closed).
    ///
    /// When the device does not read, this can take about one or two write
    /// limits ([`ClientOptions::write_timeout`]) plus 1 s for TEARDOWN and
    /// the close. Calls on other
    /// clones while this runs can return `Ok` but not be sent.
    pub async fn close(&self) -> Result<(), Error> {
        let (tx, rx) = oneshot::channel();
        {
            let mut out = self.inner.shared.outbox();
            // Checked while locked: the task drops `close` after the link closes.
            if !self.inner.link.is_open() {
                return Ok(());
            }
            out.close = Some(tx);
        }
        self.inner.shared.wake.notify_one();
        let _ = rx.await;
        self.inner.link.closed().await;
        Ok(())
    }
}

/// Button held down with [`Client::button_down`].
///
/// Call [`release`](Self::release) to release the button and to know
/// whether the release failed. When this is dropped without `release`, the
/// release is queued. Releases skip the outbox size limit, so a held button
/// is released also when the outbox is full. It holds a client clone, so
/// dropping the other clones does not stop the connection.
#[must_use = "the button is released when this is dropped"]
pub struct ButtonHold {
    client: Client,
    button: Button,
    /// True while a release must be queued on drop.
    armed: bool,
}

/// Checks at compile time that [`ButtonHold`] can move to another task.
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<ButtonHold>();
};

/// Shows the button, not the client.
impl std::fmt::Debug for ButtonHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ButtonHold")
            .field("button", &self.button)
            .field("armed", &self.armed)
            .finish_non_exhaustive()
    }
}

impl ButtonHold {
    /// The held button.
    #[must_use]
    pub const fn button(&self) -> Button {
        self.button
    }

    /// Releases the button. Fails with [`Error::Closed`] if the connection
    /// closed. The device does not answer, so `Ok` only means that the
    /// release was queued.
    pub async fn release(mut self) -> Result<(), Error> {
        self.armed = false;
        self.client.release(self.button).await
    }
}

impl Drop for ButtonHold {
    fn drop(&mut self) {
        if self.armed {
            let _ = self
                .client
                .queue(&self.button.event(false), None, None, true);
        }
    }
}

async fn wait_device_info(
    conns: &mut Connections,
    state: &mut State,
) -> Result<proto::DeviceInfoMessage, Error> {
    let mut device = None;
    loop {
        if conns.stream.has_transmit() {
            let bytes = conns.stream.take_transmit();
            tcp::write_all(&mut conns.data, &bytes, conns.write_timeout).await?;
        }
        // Messages after DEVICE_INFO in the same read are applied too, so none are lost.
        while let Some(data) = conns.stream.poll()? {
            for env in frames(data) {
                let env = env?;
                if device.is_none() && env.is::<proto::DeviceInfoMessage>() {
                    device = Some(env.payload()?);
                }
                state.apply(&env);
            }
        }
        state.publish();
        if let Some(device) = device {
            return Ok(device);
        }
        if conns.stream.has_transmit() {
            continue;
        }
        tokio::select! {
            n = conns.data.read_buf(conns.stream.receive_buffer(READ_CHUNK)) => {
                if n? == 0 {
                    return Err(Error::Disconnected);
                }
            }
            n = conns.events.read_buf(conns.event_channel.receive_buffer(READ_CHUNK)) => {
                if n? == 0 {
                    return Err(Error::Disconnected);
                }
                airplay::acknowledge_events(
                    &mut conns.events,
                    &mut conns.event_channel,
                    conns.write_timeout,
                )
                .await?;
            }
        }
    }
}

/// Identifier of the `CLIENT_UPDATES_CONFIG` request at connect. The device
/// sends its state before the reply.
const UPDATES_ID: &str = "1";

/// Identifier of the item request for a player without an item.
const ITEM_ID: &str = "item";

/// Tracks the wait of the first now playing value for the state that the
/// device sends at connect, see [`State::first_ready`].
struct FirstValue {
    /// The first value was not sent yet.
    pending: bool,
    /// The reply to [`UPDATES_ID`] came.
    updates_answered: bool,
    /// The reply to [`ITEM_ID`] came.
    item_answered: bool,
}

/// State tracked from received messages, and the channels that publish it.
struct State {
    now_playing: NowPlayingState,
    now_playing_tx: watch::Sender<NowPlaying>,
    volume: VolumeState,
    volume_tx: watch::Sender<Volume>,
    recording_tx: watch::Sender<u32>,
    /// Item that details were requested for.
    item_id: Option<String>,
    /// Bundle id and player id that the current item was requested for.
    item_requested: Option<(String, String)>,
    /// Now playing changed since the last `publish`.
    now_playing_changed: bool,
    first: FirstValue,
    /// Volume changed since the last `publish`.
    volume_changed: bool,
    /// The output device UID changed to another UID, and the volume was not
    /// asked for it yet.
    volume_query: bool,
}

impl State {
    fn new(
        now_playing_tx: watch::Sender<NowPlaying>,
        volume_tx: watch::Sender<Volume>,
        recording_tx: watch::Sender<u32>,
    ) -> Self {
        Self {
            now_playing: NowPlayingState::new(),
            now_playing_tx,
            volume: VolumeState::new(),
            volume_tx,
            recording_tx,
            item_id: None,
            item_requested: None,
            now_playing_changed: false,
            first: FirstValue {
                pending: true,
                updates_answered: false,
                item_answered: false,
            },
            volume_changed: false,
            volume_query: false,
        }
    }

    /// Updates the state. Call [`publish`](Self::publish) after a batch of messages.
    fn apply(&mut self, env: &Envelope) {
        match self.now_playing.apply(env) {
            Ok(changed) => self.now_playing_changed |= changed,
            Err(err) => tracing::debug!(%err, kind = env.kind(), "invalid now playing message"),
        }
        if self.first.pending {
            match env.identifier() {
                Some(UPDATES_ID) => self.first.updates_answered = true,
                Some(ITEM_ID) => self.first.item_answered = true,
                _ => {}
            }
        }
        match self.volume.apply(env) {
            Ok(changed) => self.volume_changed |= changed,
            Err(err) => tracing::debug!(%err, kind = env.kind(), "invalid volume message"),
        }
        if env.is::<proto::SetRecordingStateMessage>() {
            use proto::set_recording_state_message::RecordingState;

            let state = env
                .payload::<proto::SetRecordingStateMessage>()
                .ok()
                .and_then(|m| m.state);
            tracing::debug!(?state, "recording state");
            if state == Some(RecordingState::Recording as i32) {
                self.recording_tx.send_modify(|n| *n = n.wrapping_add(1));
            }
        }
    }

    /// Like [`apply`](Self::apply). After a device info message, also
    /// stores the output device UID in `shared`. A change to another UID
    /// sets `volume_query`. A change to no UID clears it.
    fn apply_shared(&mut self, env: &Envelope, shared: &Shared) {
        self.apply(env);
        if env.is::<proto::DeviceInfoMessage>() {
            let uid = self.volume.output_device_uid();
            if shared.set_output_uid(uid) {
                self.volume_query = uid.is_some();
            }
        }
    }

    /// True once each time the current item changes.
    fn item_changed(&mut self) -> bool {
        let id = self.now_playing.item_id();
        if id == self.item_id.as_deref() {
            return false;
        }
        self.item_id = id.map(str::to_owned);
        id.is_some()
    }

    /// True when the active player has a state but no item, and it is not
    /// the player that the item was requested for last. A reply without an
    /// item does not make it true again. Once the player has an item, or after
    /// another player was active, it can be asked again later.
    fn item_missing(&mut self) -> bool {
        let Some(ratv_mrp::PlayerRef {
            bundle_id,
            player_id,
            ..
        }) = self.now_playing.player_without_item()
        else {
            self.item_requested = None;
            return false;
        };
        if self
            .item_requested
            .as_ref()
            .is_some_and(|(b, p)| b == bundle_id && p == player_id)
        {
            return false;
        }
        self.item_requested = Some((bundle_id.to_owned(), player_id.to_owned()));
        true
    }

    /// Sends the requests that the last state changes need. `buf` is a
    /// work buffer.
    fn send_requests(&mut self, stream: &mut DataStream, buf: &mut BytesMut) {
        // Pushed items often lack languages, chapters and next items.
        if self.item_changed() {
            buf.clear();
            encode(
                &messages::playback_queue_details(QUEUE_LENGTH),
                Some("details"),
                buf,
            );
            stream.send(buf);
        }
        // A new connection gets no item for a paused player in the background.
        // Also asked later, when the active player has no item.
        if self.item_missing() {
            buf.clear();
            encode(&messages::playback_queue_item(), Some(ITEM_ID), buf);
            stream.send(buf);
        }
        // The volume state still has the values of the old output device.
        if std::mem::take(&mut self.volume_query)
            && let Some(uid) = self.volume.output_device_uid()
        {
            buf.clear();
            encode_volume_queries(uid, buf);
            stream.send(buf);
        }
    }

    /// True when the state that the device sends at connect is complete:
    /// the reply to [`UPDATES_ID`] came, and the active player has its item
    /// or the reply to [`ITEM_ID`] came.
    fn first_ready(&self) -> bool {
        self.first.updates_answered
            && (self.first.item_answered || self.now_playing.player_without_item().is_none())
    }

    /// Sends the first now playing value if it was not sent yet. Marks the
    /// value as changed also when it is empty, so receivers see that the
    /// device sent its state.
    fn publish_first(&mut self) {
        if !std::mem::take(&mut self.first.pending) {
            return;
        }
        self.now_playing_changed = false;
        let np = self.now_playing.now_playing();
        self.now_playing_tx.send_modify(|cur| *cur = np);
    }

    /// Publishes what changed since the last call. The first now playing
    /// value waits for [`first_ready`](Self::first_ready).
    fn publish(&mut self) {
        if self.first.pending {
            if self.first_ready() {
                self.publish_first();
            }
        } else if std::mem::take(&mut self.now_playing_changed) {
            publish(&self.now_playing_tx, self.now_playing.now_playing());
        }
        if std::mem::take(&mut self.volume_changed) {
            publish(&self.volume_tx, self.volume.volume().clone());
        }
    }
}

/// Sends `value` if it differs from the current one.
fn publish<T: PartialEq>(tx: &watch::Sender<T>, value: T) {
    tx.send_if_modified(|cur| {
        let changed = *cur != value;
        if changed {
            *cur = value;
        }
        changed
    });
}

async fn run(
    conns: Connections,
    shared: Arc<Shared>,
    link: LinkTx,
    messages: broadcast::Sender<Envelope>,
    state: State,
) {
    let session = run_session(conns, &shared, link, messages, state);
    link::run_until_dropped(session, &shared.dropped).await;
}

async fn run_session(
    mut conns: Connections,
    shared: &Shared,
    link: LinkTx,
    messages: broadcast::Sender<Envelope>,
    mut state: State,
) {
    // Waiting requests fail and `close` returns at once. A local, so it is
    // dropped before `state`: the link closes before the value receivers
    // close.
    let mut guard = CloseGuard::new(link, || {
        let mut out = shared.outbox();
        out.pending.clear();
        out.close = None;
    });
    let result = run_inner(&mut conns, shared, &messages, &mut state).await;
    let clean = result.is_ok();
    guard.reason = match result {
        Ok(()) => {
            tracing::debug!("connection closed");
            None
        }
        Err(err) => {
            tracing::debug!(%err, "connection ended");
            Some(Arc::new(err))
        }
    };
    // Before the close below, so `closed` returns before it starts. The test
    // `closed_without_feedback_answer` needs this.
    drop(guard);
    if !clean {
        // Receivers see the close also while the close below waits.
        drop((messages, state));
        conns.close().await;
    }
}

/// Reads the control data that tokio has seen as ready, without waiting
/// for more. True if any was read.
fn read_waiting(control: &TcpStream, channel: &mut Channel) -> Result<bool, Error> {
    let mut read = false;
    loop {
        match control.try_read_buf(channel.receive_buffer(READ_CHUNK)) {
            Ok(0) => return Err(Error::Disconnected),
            Ok(_) => read = true,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => return Err(e.into()),
        }
    }
    if read {
        control_replies(channel)?;
    }
    Ok(read)
}

/// Reads the control replies. They are only logged when not OK.
fn control_replies(channel: &mut Channel) -> Result<(), Error> {
    while let Some(m) = channel.poll_message()? {
        if m.status() != Some(200) {
            tracing::debug!(status = ?m.status(), "control response");
        }
    }
    Ok(())
}

/// Timer for feedback requests. No burst of them after a long write.
fn feedback_timer(start: Instant) -> tokio::time::Interval {
    let mut timer = tokio::time::interval_at(start, FEEDBACK_INTERVAL);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    timer
}

/// Runs the session. A clean end sends TEARDOWN and closes the connections.
/// After an error, the caller closes them.
async fn run_inner(
    conns: &mut Connections,
    shared: &Shared,
    messages: &broadcast::Sender<Envelope>,
    state: &mut State,
) -> Result<(), Error> {
    let mut details = BytesMut::new();
    let mut received = Vec::new();
    let mut feedback = feedback_timer(Instant::now() + FEEDBACK_INTERVAL);
    // Time of the first feedback request sent after the last control data.
    let mut unanswered: Option<Instant> = None;
    let first_limit = tokio::time::sleep(FIRST_VALUE_WAIT);
    tokio::pin!(first_limit);

    loop {
        state.send_requests(&mut conns.stream, &mut details);
        if conns.stream.has_transmit() {
            let bytes = conns.stream.take_transmit();
            tcp::write_all(&mut conns.data, &bytes, conns.write_timeout).await?;
        }
        tokio::select! {
            () = &mut first_limit, if state.first.pending => state.publish_first(),
            n = conns.control.read_buf(conns.channel.receive_buffer(READ_CHUNK)) => {
                if n? == 0 {
                    return Err(Error::Disconnected);
                }
                unanswered = None;
                control_replies(&mut conns.channel)?;
            }
            _ = feedback.tick() => {
                // After a long write, replies can wait unread.
                if read_waiting(&conns.control, &mut conns.channel)? {
                    unanswered = None;
                }
                if unanswered.is_some_and(|t| t.elapsed() > FEEDBACK_TIMEOUT) {
                    tracing::debug!("no answer to feedback");
                    return Err(Error::NoAnswer("feedback"));
                }
                tracing::trace!("feedback");
                conns.session.feedback(&mut conns.channel);
                unanswered.get_or_insert_with(Instant::now);
                airplay::flush(&mut conns.control, &mut conns.channel, conns.write_timeout)
                    .await?;
            }
            n = conns.events.read_buf(conns.event_channel.receive_buffer(READ_CHUNK)) => {
                if n? == 0 {
                    return Err(Error::Disconnected);
                }
                airplay::acknowledge_events(
                    &mut conns.events,
                    &mut conns.event_channel,
                    conns.write_timeout,
                )
                .await?;
            }
            n = conns.data.read_buf(conns.stream.receive_buffer(READ_CHUNK)) => {
                if n? == 0 {
                    return Err(Error::Disconnected);
                }
                let siri = shared.siri_elapsed();
                while let Some(bytes) = conns.stream.poll()? {
                    for env in frames(bytes) {
                        let env = env?;
                        if let Some(elapsed) = siri {
                            log_siri_message(&env, elapsed);
                        }
                        state.apply_shared(&env, shared);
                        received.push(env);
                    }
                }
                // Once per read, so a burst of updates builds the state once.
                // Before the replies, so a caller sees the new state.
                state.publish();
                // `drain` keeps the capacity for the next read.
                #[allow(clippy::iter_with_drain)]
                for env in received.drain(..) {
                    dispatch(env, shared, messages);
                }
            }
            () = shared.wake.notified() => {
                let (chunk, close, dropped) = {
                    let mut out = shared.outbox();
                    out.batches.take();
                    (out.buf.split(), out.close.take(), out.dropped)
                };
                // Sent before TEARDOWN, so a release queued before `close` arrives.
                conns.stream.send(&chunk);
                if close.is_some() || dropped {
                    if conns.stream.has_transmit() {
                        let bytes = conns.stream.take_transmit();
                        tcp::write_all(&mut conns.data, &bytes, conns.write_timeout).await?;
                    }
                    conns.teardown().await;
                    if let Some(done) = close {
                        let _ = done.send(());
                    }
                    return Ok(());
                }
            },
        }
    }
}

fn dispatch(env: Envelope, shared: &Shared, messages: &broadcast::Sender<Envelope>) {
    tracing::trace!(kind = env.kind(), id = ?env.identifier(), "received");
    #[cfg(feature = "sensitive-logs")]
    tracing::trace!(?env, "received");
    if let Some(id) = env.identifier().and_then(|id| id.parse::<u32>().ok()) {
        let reply = {
            let mut out = shared.outbox();
            out.pending
                .iter()
                .position(|(p, _)| *p == id)
                .map(|i| out.pending.swap_remove(i).1)
        };
        if let Some(reply) = reply {
            let _ = reply.send(env.clone());
        }
    }
    let _ = messages.send(env);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reused voice message is the same as a new one for each packet.
    #[test]
    fn refill_voice_matches_voice_input() {
        let mut msg = messages::voice_input(Bytes::new(), 0);
        for (packet, start) in [(&b"first"[..], 0), (b"second packet", 320), (b"", 640)] {
            let packet = Bytes::from_static(packet);
            refill_voice(&mut msg, packet.clone(), start);
            assert_eq!(msg, messages::voice_input(packet, start));
            clear_voice(&mut msg);
            let buffer = msg.data_block.as_ref().and_then(|d| d.buffer.as_ref());
            assert_eq!(buffer.and_then(|b| b.contents.as_ref()), None);
        }
        // A message of another shape is replaced.
        let mut other = proto::SendVoiceInputMessage::default();
        refill_voice(&mut other, Bytes::from_static(b"x"), 960);
        assert_eq!(other, messages::voice_input(Bytes::from_static(b"x"), 960));
        if let Some(b) = other.data_block.as_mut().and_then(|d| d.buffer.as_mut()) {
            b.packet_descriptions.clear();
        }
        refill_voice(&mut other, Bytes::from_static(b"y"), 1280);
        assert_eq!(other, messages::voice_input(Bytes::from_static(b"y"), 1280));
    }

    /// After a long write, one feedback request is sent, not a burst.
    #[tokio::test(start_paused = true)]
    async fn feedback_after_long_write() {
        let mut timer = feedback_timer(Instant::now());
        timer.tick().await;
        tokio::time::advance(Duration::from_secs(10)).await;
        timer.tick().await;
        // Own limit: a tick that must not come.
        let next = tokio::time::timeout(Duration::from_millis(1), timer.tick()).await;
        assert!(next.is_err());
    }

    fn env<P: Payload>(payload: &P, id: Option<&str>) -> Envelope {
        let mut buf = BytesMut::new();
        encode(payload, id, &mut buf);
        frames(buf.freeze()).next().unwrap().unwrap()
    }

    fn state() -> (State, watch::Receiver<NowPlaying>) {
        let (np_tx, np_rx) = watch::channel(NowPlaying::default());
        let (volume_tx, _) = watch::channel(Volume::default());
        let (recording_tx, _) = watch::channel(0);
        (State::new(np_tx, volume_tx, recording_tx), np_rx)
    }

    fn player_path(bundle: &str) -> proto::PlayerPath {
        proto::PlayerPath {
            client: Some(proto::NowPlayingClient {
                bundle_identifier: Some(bundle.into()),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// The active app with a paused player that has no item.
    fn paused_without_item(state: &mut State) {
        let path = player_path("com.apple.TVMusic");
        state.apply(&env(
            &proto::SetNowPlayingClientMessage {
                client: path.client.clone(),
            },
            None,
        ));
        state.apply(&env(
            &proto::SetStateMessage {
                player_path: Some(path),
                playback_state: Some(proto::playback_state::Enum::Paused as i32),
                ..Default::default()
            },
            None,
        ));
    }

    fn updates_reply() -> Envelope {
        env(
            &proto::ClientUpdatesConfigMessage::default(),
            Some(UPDATES_ID),
        )
    }

    /// The first value waits for the reply that ends the state of the
    /// device at connect. It counts as a change, also when it is empty.
    #[test]
    fn first_value_waits_for_the_state_at_connect() {
        let (mut state, rx) = state();
        state.publish();
        assert!(!rx.has_changed().unwrap());
        state.apply(&updates_reply());
        state.publish();
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow(), NowPlaying::default());

        // With data: nothing is sent before the reply.
        let (mut state, mut rx) = self::state();
        paused_without_item(&mut state);
        state.publish();
        assert!(!rx.has_changed().unwrap());
        assert_eq!(rx.borrow().app, None);
        // The player has no item: the value also waits for the item reply.
        state.apply(&updates_reply());
        state.publish();
        assert!(!rx.has_changed().unwrap());
        state.apply(&env(&proto::SetStateMessage::default(), Some(ITEM_ID)));
        state.publish();
        assert!(rx.has_changed().unwrap());
        assert_eq!(
            rx.borrow_and_update().app.as_deref(),
            Some("com.apple.TVMusic")
        );
        // Later values are sent only when they differ.
        state.apply(&updates_reply());
        state.publish();
        assert!(!rx.has_changed().unwrap());
        state.apply(&env(
            &proto::SetStateMessage {
                player_path: Some(player_path("com.apple.TVMusic")),
                playback_state: Some(proto::playback_state::Enum::Playing as i32),
                ..Default::default()
            },
            None,
        ));
        state.publish();
        assert!(rx.has_changed().unwrap());
        assert_eq!(rx.borrow().state, Some(PlaybackState::Playing));
    }

    /// The item reply can come before the reply that ends the state.
    #[test]
    fn first_value_with_item_reply_first() {
        let (mut state, rx) = state();
        paused_without_item(&mut state);
        state.apply(&env(&proto::SetStateMessage::default(), Some(ITEM_ID)));
        state.publish();
        assert!(!rx.has_changed().unwrap());
        state.apply(&updates_reply());
        state.publish();
        assert!(rx.has_changed().unwrap());
        assert_eq!(rx.borrow().app.as_deref(), Some("com.apple.TVMusic"));
    }

    /// `publish_first` sends the value without the replies. The timer in
    /// `run_inner` calls it.
    #[test]
    fn first_value_wait_has_a_limit() {
        let (mut state, mut rx) = state();
        paused_without_item(&mut state);
        state.publish();
        assert!(!rx.has_changed().unwrap());
        state.publish_first();
        assert!(rx.has_changed().unwrap());
        assert_eq!(
            rx.borrow_and_update().app.as_deref(),
            Some("com.apple.TVMusic")
        );
        // Only once.
        state.publish_first();
        assert!(!rx.has_changed().unwrap());
    }

    #[test]
    fn outbox_debug_shows_no_content() {
        let shared = Shared::default();
        shared.outbox().buf.extend_from_slice(b"typed secret");
        let text = format!("{shared:?}");
        assert!(!text.contains("typed secret"), "{text}");
        assert!(text.contains("buf_len: 12"), "{text}");
    }
}
