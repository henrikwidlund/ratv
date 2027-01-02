//! Media Remote Protocol over AirPlay 2: playback, now playing, buttons and volume.
//!
//! The AirPlay port is the one of the `_airplay._tcp` service (usually 7000).
//! Companion credentials work for AirPlay on the tested tvOS versions.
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
use std::sync::atomic::{AtomicBool, Ordering};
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
use ratv_mrp::{
    Header, NowPlayingState, PathPayload, PlayerPathBytes, UuidText, VolumeState, encode,
    encode_type, frames, messages, try_encode, try_encode_with_path,
};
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
use crate::{Argument, Credentials, Error, SecretString, log, mac, rng, tcp};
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

/// The largest number of songs of [`Client::play_apple_music_songs`]. A
/// choice of the library, not a limit of the device.
pub const MAX_QUEUE_SONGS: usize = 500;
/// Most songs that one `PlayItemInPlaybackQueue` of
/// [`Client::play_apple_music_songs`] moves. The device took a move of 90
/// songs and refused one of 100.
const MAX_MOVE: i32 = 50;
/// Wait before each move of [`Client::play_apple_music_songs`] after the
/// first. The device takes moves with no time between them, but some of
/// them then have no effect.
const MOVE_GAP: Duration = Duration::from_millis(300);
/// Most times that one [`Client::play_apple_music_songs`] call sends a
/// refused move again.
const MAX_MOVE_RETRIES: u32 = 10;

/// Apple Music catalog songs for [`Client::play_apple_music_songs`].
///
/// ```
/// use ratv::mrp::AppleMusicSongs;
///
/// // An album from its third song.
/// let ids = [1_440_935_808, 1_440_935_809, 1_440_935_810];
/// let mut songs = AppleMusicSongs::new(&ids);
/// songs.album = Some(1_440_935_467);
/// songs.start = 2;
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AppleMusicSongs<'a> {
    /// The song ids, in play order: at least one and at most
    /// [`MAX_QUEUE_SONGS`].
    pub songs: &'a [u64],
    /// The album id, if all songs are from one album.
    pub album: Option<u64>,
    /// The index in `songs` of the song to start with.
    pub start: usize,
}

impl<'a> AppleMusicSongs<'a> {
    /// The songs with no album id, from the first song.
    #[must_use]
    pub const fn new(songs: &'a [u64]) -> Self {
        Self {
            songs,
            album: None,
            start: 0,
        }
    }

    /// Checks the song list, then the start index.
    pub(crate) const fn check(&self) -> Result<(), Error> {
        if self.songs.is_empty() || self.songs.len() > MAX_QUEUE_SONGS {
            return Err(Error::InvalidArgument(Argument::Songs));
        }
        if self.start >= self.songs.len() {
            return Err(Error::InvalidArgument(Argument::StartIndex));
        }
        Ok(())
    }
}

/// The error values of the answer to a command. All are 0 for an answer
/// that is no command result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CommandAnswer {
    send_error: i32,
    handler_status: i32,
    /// The send error of the `commandResult` field.
    nested_send_error: i32,
}

impl CommandAnswer {
    /// Fails if the send error or the handler status is not 0. With
    /// `nested`, a nested send error also fails, and it is the send error
    /// of the error when the answer has no send error of its own.
    const fn check(self, nested: bool) -> Result<(), Error> {
        let send_error = if nested && self.send_error == 0 {
            self.nested_send_error
        } else {
            self.send_error
        };
        if send_error == 0 && self.handler_status == 0 {
            Ok(())
        } else {
            Err(Error::CommandFailed {
                send_error,
                handler_status: self.handler_status,
            })
        }
    }

    /// True if the answer has no send error of its own, the handler status
    /// 0 and the nested send error `InvalidOptions`. A
    /// `PlayItemInPlaybackQueue` that comes too soon after
    /// `SetPlaybackQueue` is answered like this.
    const fn is_refused(self) -> bool {
        self.send_error == 0
            && self.handler_status == 0
            && self.nested_send_error == proto::send_error::Enum::InvalidOptions as i32
    }
}

/// The `PlayItemInPlaybackQueue` moves of one
/// [`Client::play_apple_music_songs`] call to its start song.
///
/// One move is at most [`MAX_MOVE`] songs. The first move is sent at once,
/// each later one [`MOVE_GAP`] after the answer of the one before. A
/// refused move is sent again, at most [`MAX_MOVE_RETRIES`] times in all.
#[derive(Debug)]
struct Moves {
    /// Songs between the current item and the start song.
    left: i32,
    /// Refused moves that were sent again.
    retries: u32,
    /// True after the first move.
    sent: bool,
}

impl Moves {
    /// The moves to the song with the index `start`.
    const fn new(start: i32) -> Self {
        Self {
            left: start,
            retries: 0,
            sent: false,
        }
    }

    /// The wait before the next move and its queue offset. `None` when the
    /// current item is the start song.
    fn next(&mut self) -> Option<(Duration, i32)> {
        if self.left <= 0 {
            return None;
        }
        let wait = if self.sent { MOVE_GAP } else { Duration::ZERO };
        self.sent = true;
        Some((wait, self.left.min(MAX_MOVE)))
    }

    /// Takes the answer to the move with the queue offset `offset`. Fails
    /// if the move failed and is not sent again.
    fn answered(&mut self, offset: i32, answer: CommandAnswer) -> Result<(), Error> {
        if answer.is_refused() && self.retries < MAX_MOVE_RETRIES {
            self.retries += 1;
        } else {
            answer.check(true)?;
            self.left -= offset;
        }
        Ok(())
    }
}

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
                .queue(&Button::Siri.event(false), Answer::None, true);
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

/// AirPlay pairing that waits for the PIN shown on the device, or for the
/// AirPlay password of a device that requires one.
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
///
/// Complete it with [`PinPrompt::finish`]. A device that requires an AirPlay
/// password shows no PIN: complete it with
/// [`PinPrompt::finish_with_password`] then.
///
/// Fails with [`Error::InvalidArgument`] if `options.timeout` is zero or
/// `options.name` has a control character.
///
/// Fails with `Error::Airplay(AccessDenied)` if the device answers
/// `POST /pair-pin-start` or pair-setup M1 with status 403. An Apple TV 4K
/// (AppleTV18,1, tvOS 27.3.1) answers so when "Allow Access" in its AirPlay
/// settings is "Only People Sharing This Home". It shows no PIN then.
/// Pairing again does not help: the user must change the setting.
/// `Device::pairing_disabled` of a scan tells the setting.
/// [`Error::is_access_denied`] is true for the error.
pub async fn pair(addr: SocketAddr, options: &PairOptions) -> Result<PinPrompt, Error> {
    options.check()?;
    let span = log::session("airplay pairing", Some(addr));
    pair_inner(addr, options, span.clone())
        .instrument(span)
        .await
}

/// `AccessDenied` for status 403, for the requests of the pairing start.
/// Every other error stays as it is.
fn access_denied(err: Error) -> Error {
    match err {
        Error::Airplay(ratv_airplay::Error::Status(403)) => {
            Error::Airplay(ratv_airplay::Error::AccessDenied)
        }
        err => err,
    }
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
    link.receive().await.map_err(access_denied)?;
    let (m1, state) = pair_setup::start(false);
    let m2 = link.step(&m1, name).await.map_err(access_denied)?;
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
    ///
    /// A device that requires an AirPlay password shows no PIN: use
    /// [`finish_with_password`](Self::finish_with_password) then.
    pub async fn finish(self, pin: &str) -> Result<Credentials, Error> {
        let span = self.span.clone();
        async {
            crate::check_pin(pin)?;
            self.finish_inner(pin, "PIN accepted").await
        }
        .instrument(span)
        .await
    }

    /// Completes pairing with the AirPlay password of the device as the
    /// secret. Use it when the device requires an AirPlay password ("Require
    /// Password" in its AirPlay settings): it shows no PIN then.
    /// `Device::airplay_password_required` of a scan tells it.
    ///
    /// Fails with [`Error::InvalidArgument`] and sends nothing if `password`
    /// is empty. The prompt is used up then, so pairing must start again.
    /// Every other text is used as it is. A wrong password fails with the
    /// error of the device, as a wrong PIN does. Whether such a try counts
    /// toward the lock of `Error::is_password_locked` is not known.
    pub async fn finish_with_password(self, password: &SecretString) -> Result<Credentials, Error> {
        let span = self.span.clone();
        async {
            let password = crate::check_password(password)?;
            self.finish_inner(password, "password accepted").await
        }
        .instrument(span)
        .await
    }

    /// Runs pair-setup M3 to M6 with `secret`, the PIN or the password.
    /// Logs `accepted` when the device took it.
    async fn finish_inner(
        self,
        secret: &str,
        accepted: &'static str,
    ) -> Result<Credentials, Error> {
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
        let (m3, state) = state.submit_pin(secret, &mut rng)?;
        let m4 = link.step(&m3, name).await?;
        let verified = state.handle_m4(&m4.body())?;
        tracing::debug!("{accepted}");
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
    /// Encoded path of the active player, for commands and queue requests.
    /// `None` without an active app, or when the path is over its size
    /// limit. Written at connect and by the task, read by clients. Never
    /// locked together with `outbox`.
    player_path: Mutex<Option<PlayerPathBytes>>,
}

#[derive(Default)]
struct Outbox {
    /// Encoded messages to send.
    buf: BytesMut,
    /// Counts how often the task took the buffer, and tracks removed messages.
    batches: Batches,
    /// Requests that wait for a response, by identifier.
    pending: Vec<(RequestId, oneshot::Sender<Envelope>)>,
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

    /// The stored path of the active player. A clone shares the bytes. The
    /// lock is not held after this returns.
    fn player_path(&self) -> Option<PlayerPathBytes> {
        self.player_path
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Stores the path of the active player.
    fn set_player_path(&self, path: Option<PlayerPathBytes>) {
        *self
            .player_path
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = path;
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
    encode_new(&messages::get_volume(uid), Some(RequestId::new()), out);
    encode_new(
        &messages::get_volume_muted(uid),
        Some(RequestId::new()),
        out,
    );
    encode_new(
        &messages::get_volume_control_capabilities(uid),
        Some(RequestId::new()),
        out,
    );
}

/// Identifier of a request: a random UUID. Its text is 36 characters in
/// upper case, as iOS sends it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RequestId([u8; 16]);

impl RequestId {
    fn new() -> Self {
        Self(rng::uuid_bytes())
    }

    const fn text(self) -> UuidText {
        UuidText::new(self.0)
    }

    /// The request identifier of a received message, if it is a UUID. Upper
    /// and lower case give the same identifier.
    fn parse(env: &Envelope) -> Option<Self> {
        env.identifier_uuid().map(Self)
    }
}

impl core::fmt::Debug for RequestId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.text().as_str())
    }
}

/// A new unique identifier for a message, or a new UUID for a field of a
/// message: 36 characters in upper case.
fn new_uuid() -> UuidText {
    UuidText::new(rng::uuid_bytes())
}

/// Calls `f` with the header of a message to send: a new unique identifier
/// and the request identifier `id`.
fn with_header<T>(id: Option<RequestId>, f: impl FnOnce(Header<'_>) -> T) -> T {
    let (id, unique) = (id.map(RequestId::text), new_uuid());
    f(Header {
        identifier: id.as_ref().map(UuidText::as_str),
        unique_identifier: Some(unique.as_str()),
    })
}

/// Encodes a message with a new unique identifier and the request
/// identifier `id`.
fn encode_new<P: Payload>(msg: &P, id: Option<RequestId>, out: &mut BytesMut) {
    with_header(id, |header| encode(msg, header, out));
}

/// Like [`encode_new`] for a request, with `path` appended as the player
/// path.
fn encode_new_with_path<P: PathPayload>(
    msg: &P,
    id: RequestId,
    path: Option<&PlayerPathBytes>,
    out: &mut BytesMut,
) {
    // Far below any size limit: the message is small and the path is bounded.
    let _ = with_header(Some(id), |header| {
        try_encode_with_path(msg, header, path, usize::MAX, out)
    });
}

/// Sets `requestID` of a queue request to a new UUID, as iOS does.
fn with_request_id(
    mut msg: proto::PlaybackQueueRequestMessage,
) -> proto::PlaybackQueueRequestMessage {
    msg.request_id = Some(new_uuid().as_str().to_owned());
    msg
}

/// What [`Client::queue`] does about the answer to a message.
enum Answer {
    /// The message gets no request identifier.
    None,
    /// The message gets a request identifier. Its answer goes only to the
    /// receivers of [`Client::messages`].
    Ignored,
    /// The message gets a request identifier. Its answer goes to this sender.
    Awaited(oneshot::Sender<Envelope>),
}

impl Client {
    /// Connects to the AirPlay service at `addr` and starts an MRP session.
    /// The device info of the client has the values that the media remote
    /// service of iOS sends, with the name, the identifier and the iOS
    /// build from `options`.
    /// Fails with [`Error::InvalidArgument`] if `options` has a time limit of
    /// zero or an empty `airplay_password`.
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
        let password = options.airplay_password.as_ref();
        let write_timeout = options.write_timeout;
        let mut conns =
            airplay::connect(addr, credentials, &identity, password, step, write_timeout).await?;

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
        encode_new(&info, Some(RequestId::new()), &mut out);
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
        encode_new(&messages::connected(), None, &mut out);
        let updates = RequestId::new();
        state.first.updates_id = Some(updates);
        encode_new(&messages::client_updates_config(), Some(updates), &mut out);
        with_header(Some(RequestId::new()), |header| {
            encode_type(
                proto::protocol_message::Type::GetKeyboardSessionMessage,
                header,
                &mut out,
            );
        });
        // Initial volume.
        if let Some(uid) = state.volume.output_device_uid() {
            encode_volume_queries(uid, &mut out);
        }
        conns.stream.send(&out);

        let (link_tx, link) = Link::new();
        let (messages, _) = broadcast::channel(MESSAGE_CAPACITY);
        // The origin of the player path has the name of this device info.
        state.origin = Some((device.name.clone(), rng::origin_identifier()));
        state.store_path(&shared);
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
    /// The request has a new UUID as `requestID` and, if an app is active,
    /// the player path of the active player.
    ///
    /// The values are what the device reports. With a paused app in the
    /// background, now playing can keep the paused item while the Home Screen
    /// is in front.
    ///
    /// Fails like [`request`](Self::request), for example with
    /// [`Error::Closed`] or [`Error::NoAnswer`]. An error answer counts as
    /// success, because the device answered.
    pub async fn refresh(&self) -> Result<(), Error> {
        let msg = with_request_id(messages::playback_queue_item());
        match self.request_with_path(&msg).await {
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
    /// Answers are also received here, for example the answer to
    /// [`set_volume`](Self::set_volume), which no call waits for. The
    /// request identifier of an answer is a UUID
    /// ([`Envelope::identifier_uuid`]).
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

    /// Encodes `msg` into the outbox and wakes the background task. The
    /// message gets a new unique identifier and, unless `answer` is
    /// [`Answer::None`], a new request identifier, which is returned. A
    /// `release` skips the outbox size limit. A message over 4 MiB after
    /// encoding fails with [`Error::InvalidArgument`] and is not queued.
    fn queue<P: Payload>(
        &self,
        msg: &P,
        answer: Answer,
        release: bool,
    ) -> Result<(Queued, Option<RequestId>), Error> {
        self.log_during_siri(msg);
        self.queue_encoded(answer, release, |header, out| {
            try_encode(msg, header, datastream::MAX_MESSAGE_LEN, out)
        })
    }

    /// Like [`queue`](Self::queue), with the path of the active player
    /// appended as the player path of `msg`.
    fn queue_with_path<P: PathPayload>(
        &self,
        msg: &P,
        answer: Answer,
    ) -> Result<(Queued, Option<RequestId>), Error> {
        self.log_during_siri(msg);
        // The path lock is released before the outbox lock is taken.
        let path = self.inner.shared.player_path();
        self.queue_encoded(answer, false, |header, out| {
            try_encode_with_path(msg, header, path.as_ref(), datastream::MAX_MESSAGE_LEN, out)
        })
    }

    /// Logs a message that is sent while Siri is active.
    fn log_during_siri<P: Payload>(&self, msg: &P) {
        // Voice packets are logged by `Siri`.
        if P::TYPE != proto::SendVoiceInputMessage::TYPE
            && let Some(elapsed) = self.inner.shared.siri_elapsed()
        {
            #[cfg(feature = "sensitive-logs")]
            tracing::debug!(parent: &self.inner.span, kind = P::TYPE, name = type_name(P::TYPE), ?elapsed, fields = %PayloadFields(msg), "sent during Siri");
            #[cfg(not(feature = "sensitive-logs"))]
            {
                let _ = msg;
                tracing::debug!(parent: &self.inner.span, kind = P::TYPE, name = type_name(P::TYPE), ?elapsed, "sent during Siri");
            }
        }
    }

    /// The shared part of [`queue`](Self::queue) and
    /// [`queue_with_path`](Self::queue_with_path). `encode` writes the
    /// message with the given header into the outbox, or returns its length
    /// if it is too large.
    fn queue_encoded(
        &self,
        answer: Answer,
        release: bool,
        encode: impl FnOnce(Header<'_>, &mut BytesMut) -> Result<(), usize>,
    ) -> Result<(Queued, Option<RequestId>), Error> {
        // Both identifiers are made before the outbox is locked.
        let id = (!matches!(answer, Answer::None)).then(RequestId::new);
        let (id_text, unique) = (id.map(RequestId::text), new_uuid());
        let header = Header {
            identifier: id_text.as_ref().map(UuidText::as_str),
            unique_identifier: Some(unique.as_str()),
        };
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
            encode(header, &mut out.buf)
                .map_err(|_| Error::InvalidArgument(Argument::MessageSize))?;
            if let (Some(id), Answer::Awaited(reply)) = (id, answer) {
                out.pending.retain(|(_, tx)| !tx.is_closed());
                out.pending.push((id, reply));
            }
            out.batches.queued(start, out.buf.len())
        };
        self.inner.shared.wake.notify_one();
        Ok((queued, id))
    }

    /// Sends a message and waits for the response with the same identifier.
    /// Device errors are returned as `Err`.
    /// The message types are in [`proto`]. Read the response with
    /// [`Envelope::payload`].
    ///
    /// The message gets a new UUID as its request identifier and another as
    /// its unique identifier. It is sent as given: no command options and
    /// no player path are added.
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
        self.answer_to(P::TYPE, |answer| self.queue(msg, answer, false))
            .await
    }

    /// Like [`request`](Self::request), with the path of the active player
    /// appended as the player path of `msg`.
    async fn request_with_path<P: PathPayload>(&self, msg: &P) -> Result<Envelope, Error> {
        self.answer_to(P::TYPE, |answer| self.queue_with_path(msg, answer))
            .await
    }

    /// The shared part of [`request`](Self::request) and
    /// [`request_with_path`](Self::request_with_path). `queue` queues the
    /// message of type `kind` with the given answer sender.
    async fn answer_to(
        &self,
        kind: i32,
        queue: impl FnOnce(Answer) -> Result<(Queued, Option<RequestId>), Error>,
    ) -> Result<Envelope, Error> {
        let start = std::time::Instant::now();
        let (tx, rx) = oneshot::channel();
        let (queued, id) = queue(Answer::Awaited(tx))?;
        tracing::trace!(parent: &self.inner.span, kind, ?id, "request");
        let Ok(env) = tokio::time::timeout(self.inner.timeout, rx).await else {
            let removed = self.inner.shared.outbox().remove(queued);
            tracing::debug!(parent: &self.inner.span, kind, ?id, removed, "request timed out");
            let name = proto::protocol_message::Type::try_from(kind)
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
            tracing::debug!(parent: &self.inner.span, kind, ?id, ?elapsed, %err, "request failed");
            return Err(err.into());
        }
        tracing::trace!(parent: &self.inner.span, kind, ?id, ?elapsed, "response");
        Ok(env)
    }

    /// Sends a message without waiting for a response. `Ok` only means that
    /// the message was queued. Fails with [`Error::Closed`],
    /// [`Error::QueueFull`], or [`Error::InvalidArgument`] for a message over
    /// 4 MiB after encoding ([`Error::is_too_large`]); then it was not sent.
    ///
    /// The message gets a new UUID as its unique identifier and no request
    /// identifier. It is sent as given: no command options and no player
    /// path are added.
    #[allow(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "async, so waiting for queue space can be added without an API change"
    )]
    pub async fn send<P: Payload>(&self, msg: &P) -> Result<(), Error> {
        tracing::trace!(parent: &self.inner.span, kind = P::TYPE, "send");
        self.queue(msg, Answer::None, false).map(drop)
    }

    /// Sends a message with a request identifier and does not wait for the
    /// answer. An answer goes to the receivers of
    /// [`messages`](Self::messages). Fails like [`send`](Self::send).
    #[allow(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "async like `send`"
    )]
    async fn send_with_id<P: Payload>(&self, msg: &P) -> Result<(), Error> {
        tracing::trace!(parent: &self.inner.span, kind = P::TYPE, "send with identifier");
        self.queue(msg, Answer::Ignored, false).map(drop)
    }

    /// Sends a button up event. Skips the outbox size limit, so a held
    /// button is released also when the outbox is full.
    #[allow(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "async like `send`"
    )]
    async fn release(&self, button: Button) -> Result<(), Error> {
        let msg = button.event(false);
        tracing::trace!(parent: &self.inner.span, kind = proto::SendButtonEventMessage::TYPE, "release");
        self.queue(&msg, Answer::None, true).map(drop)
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
    /// Both events are queued together, so both are sent or neither: when it
    /// fails, no event of the button was queued.
    #[allow(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "async like `send`"
    )]
    pub async fn press(&self, button: Button) -> Result<(), Error> {
        let (down, up) = (button.event(true), button.event(false));
        tracing::trace!(parent: &self.inner.span, kind = proto::SendButtonEventMessage::TYPE, "press");
        self.log_during_siri(&down);
        self.log_during_siri(&up);
        // The identifiers are made before the outbox is locked.
        let unique = [new_uuid(), new_uuid()];
        {
            let mut out = self.inner.shared.outbox();
            // Nothing is queued on a closed link.
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            let start = out.buf.len();
            if start > MAX_OUTBOX {
                return Err(Error::QueueFull);
            }
            for (msg, unique) in [&down, &up].into_iter().zip(&unique) {
                let header = Header {
                    identifier: None,
                    unique_identifier: Some(unique.as_str()),
                };
                if try_encode(msg, header, datastream::MAX_MESSAGE_LEN, &mut out.buf).is_err() {
                    out.buf.truncate(start);
                    return Err(Error::InvalidArgument(Argument::MessageSize));
                }
            }
        }
        self.inner.shared.wake.notify_one();
        Ok(())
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
    ///
    /// The command has the options that iOS sends: a new UUID as
    /// `commandID` and `sendOptions` 0. It also names the active player
    /// with a player path, if an app is active. The path is never older
    /// than the [`now_playing`](Self::now_playing) value that the caller
    /// saw. It can be newer: then the command goes to the player that is
    /// active now, as a command without a path does.
    pub async fn command(&self, command: Command) -> Result<(), Error> {
        self.run_command(&mut messages::command(command)).await
    }

    /// Seeks to `position` seconds. A position that is not finite gives
    /// [`Error::InvalidArgument`].
    pub async fn seek(&self, position: f64) -> Result<(), Error> {
        let position = crate::finite(position, Argument::Position)?;
        self.run_command(&mut messages::seek(position)).await
    }

    /// Skips `seconds` forward, or backward if negative. A value that is not
    /// finite as `f32` gives [`Error::InvalidArgument`].
    pub async fn skip(&self, seconds: f64) -> Result<(), Error> {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "the protocol field is a float"
        )]
        let seconds = seconds as f32;
        crate::finite(f64::from(seconds), Argument::Seconds)?;
        self.run_command(&mut messages::skip(seconds)).await
    }

    /// Sets the shuffle mode.
    pub async fn set_shuffle(&self, mode: ShuffleMode) -> Result<(), Error> {
        self.run_command(&mut messages::shuffle(mode)).await
    }

    /// Sets the repeat mode.
    pub async fn set_repeat(&self, mode: RepeatMode) -> Result<(), Error> {
        self.run_command(&mut messages::repeat(mode)).await
    }

    /// Sends a command with the options and the player path that iOS sends:
    /// a new `commandID`, `sendOptions` 0 and the path of the active player.
    /// A `sendOptions` value and a player path that `msg` has are kept.
    /// The send error of the `commandResult` field of the answer is not
    /// read.
    ///
    /// `msg` is a reference, so that the future of the caller holds the
    /// message once.
    async fn run_command(&self, msg: &mut proto::SendCommandMessage) -> Result<(), Error> {
        self.command_answer(msg).await?.check(false)
    }

    /// Sends a command of [`play_apple_music_songs`](Self::play_apple_music_songs),
    /// as [`run_command`](Self::run_command) does. A send error in the
    /// `commandResult` field of the answer also fails.
    async fn run_music_command(&self, msg: &mut proto::SendCommandMessage) -> Result<(), Error> {
        self.command_answer(msg).await?.check(true)
    }

    /// Sends a command, see [`run_command`](Self::run_command), and returns
    /// the error values of its answer. Sets the options in `msg`, so use a
    /// new message for each send.
    async fn command_answer(
        &self,
        msg: &mut proto::SendCommandMessage,
    ) -> Result<CommandAnswer, Error> {
        messages::resolve_command(msg, new_uuid().as_str());
        let env = self.request_with_path(msg).await?;
        let Ok(result) = env.payload::<proto::SendCommandResultMessage>() else {
            tracing::debug!(parent: &self.inner.span, kind = env.kind(), "command reply without a result");
            return Ok(CommandAnswer::default());
        };
        Ok(CommandAnswer {
            send_error: result.send_error.unwrap_or(0),
            handler_status: result.handler_return_status.unwrap_or(0),
            nested_send_error: result
                .command_result
                .and_then(|r| r.send_error)
                .unwrap_or(0),
        })
    }

    /// Requests the image of the current item in about this size in pixels.
    /// A size of 0 keeps the aspect ratio. [`NowPlaying::artwork_url_sized`] has
    /// another rule for 0.
    /// `None` if the item has no image.
    ///
    /// Right after connect the device may not answer with an image yet.
    /// Wait until [`NowPlaying::artwork_id`] is set, and fetch again when it changes.
    ///
    /// The request has a new UUID as `requestID` and, if an app is active,
    /// the player path of the active player.
    ///
    /// When no app plays, the device can answer with
    /// [`ErrorCodes::CouldNotFindNowPlayingClient`], see
    /// [`Error::mrp_device_code`].
    pub async fn artwork(&self, width: u32, height: u32) -> Result<Option<Artwork>, Error> {
        // The device keeps the aspect ratio for -1.
        let size = |v: u32| if v == 0 { -1.0 } else { f64::from(v) };
        let msg = with_request_id(messages::playback_queue_request(size(width), size(height)));
        let env = self.request_with_path(&msg).await?;
        Ok(ratv_mrp::artwork(&env)?)
    }

    /// Sets the volume of the device, 0.0 to 1.0. Fails with
    /// [`Error::VolumeNotAvailable`] if [`Volume::available`] is false. NaN
    /// gives [`Error::InvalidArgument`]; other values are limited to 0.0 to
    /// 1.0. On a closed connection, fails with [`Error::Closed`].
    /// The call does not wait for an answer, so `Ok` only means that the
    /// message was queued. An answer of the device goes to
    /// [`messages`](Self::messages).
    pub async fn set_volume(&self, volume: f32) -> Result<(), Error> {
        let volume = crate::volume_level(volume)?;
        self.check_volume()?;
        let msg = self.with_output_uid(|uid| messages::set_volume(volume, uid))?;
        self.send_with_id(&msg).await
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
    /// The call does not wait for an answer, so `Ok` only means that the
    /// message was queued. An answer of the device goes to
    /// [`messages`](Self::messages).
    pub async fn set_muted(&self, muted: bool) -> Result<(), Error> {
        self.check_volume()?;
        let msg = self.with_output_uid(|uid| messages::set_volume_muted(muted, uid))?;
        self.send_with_id(&msg).await
    }

    /// Sets the playback rate, 1.0 is normal speed.
    /// Rates the app lists are in [`NowPlaying::supported_rates`], normal speeds in
    /// [`NowPlaying::playback_speeds`]. Apps handle other rates in their own way:
    /// the Apple TV app changes its fast forward speed, and Apple Podcasts skips to the
    /// next episode. So a rate that is not finite gives
    /// [`Error::InvalidArgument`], and a rate that [`NowPlaying::accepts_rate`]
    /// does not accept gives [`Error::NotListed`] with
    /// [`Command::ChangePlaybackRate`]. Neither is sent. A rate close to a listed
    /// rate sends the listed rate, see [`NowPlaying::listed_rate`]. To get
    /// back to normal speed after fast forward or rewind, send [`Command::Play`]. Right after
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
        self.run_command(&mut messages::playback_rate(rate)).await
    }

    /// Rates the current item. The range is in [`NowPlaying::rating_range`].
    /// A rating that is not finite gives [`Error::InvalidArgument`].
    pub async fn set_rating(&self, rating: f32) -> Result<(), Error> {
        crate::finite(f64::from(rating), Argument::Rating)?;
        self.run_command(&mut messages::rate_track(rating)).await
    }

    /// Likes the current item, or removes the like. See [`NowPlaying::liked`].
    pub async fn set_liked(&self, liked: bool) -> Result<(), Error> {
        self.run_command(&mut messages::like_track(liked)).await
    }

    /// Dislikes the current item, or removes the dislike. See [`NowPlaying::disliked`].
    pub async fn set_disliked(&self, disliked: bool) -> Result<(), Error> {
        self.run_command(&mut messages::dislike_track(disliked))
            .await
    }

    /// Turns on an audio or subtitle language from [`NowPlaying::audio_languages`]
    /// or [`NowPlaying::subtitle_languages`].
    pub async fn enable_language(&self, option: &LanguageOption) -> Result<(), Error> {
        self.run_command(&mut messages::enable_language(option))
            .await
    }

    /// Turns off a language. To turn off subtitles, use [`disable_subtitles`](Self::disable_subtitles),
    /// which also works when subtitles are automatic.
    pub async fn disable_language(&self, option: &LanguageOption) -> Result<(), Error> {
        self.run_command(&mut messages::disable_language(option))
            .await
    }

    /// Turns off subtitles.
    pub async fn disable_subtitles(&self) -> Result<(), Error> {
        // With only the type, the device can show another subtitle track instead.
        let mut msg = {
            let np = self.inner.now_playing.borrow();
            match np.subtitle_language.as_ref() {
                Some(o) if !np.subtitles_auto() => messages::disable_language(o),
                _ => messages::disable_subtitles(),
            }
        };
        self.run_command(&mut msg).await
    }

    /// Plays `NowPlaying::up_next[index]`.
    pub async fn play_queue_item(&self, index: usize) -> Result<(), Error> {
        let offset = i32::try_from(index).map_or(i32::MAX, |i| i.saturating_add(1));
        self.run_command(&mut messages::play_queue_offset(offset))
            .await
    }

    /// Replaces the queue of the Music app with these Apple Music catalog
    /// songs and plays the song `songs.songs[songs.start]`.
    ///
    /// The ids are the numbers in `music.apple.com` links (the album id is
    /// the last part of the path, the song id is the value of `i`) and in
    /// the answers of the public iTunes lookup. Set
    /// [`album`](AppleMusicSongs::album) only when all songs are from that
    /// album. The device needs an Apple Music subscription, as far as
    /// known. Songs that are only in the library of a user, playlists and
    /// radio stations cannot be played.
    ///
    /// The Music app does not come to the front: it plays in the
    /// background, and another app that plays is paused. To show the Music
    /// app, launch `com.apple.TVMusic` over Companion.
    ///
    /// # Steps
    ///
    /// Each step is sent after the answer of the step before, and each
    /// names the Music app, also when another app is the active one:
    ///
    /// 1. `PrepareForSetQueue`.
    /// 2. `SetPlaybackQueue` with all songs. With `start` 0 the device starts the first song, and
    ///    the call ends here.
    /// 3. `PlayItemInPlaybackQueue` moves to the start song, each of at most 50 songs. The call
    ///    waits 300 ms before each move after the first. The device sometimes refuses a move that
    ///    comes soon after step 2. A refused move is sent again after 300 ms, at most 10 times in
    ///    one call. So the waits of one call add up to at most 5.7 s; the time of the answers comes
    ///    on top.
    /// 4. `Play`.
    ///
    /// The full list is in the queue also with a start index, so "previous"
    /// reaches the songs before the start song.
    ///
    /// Send no other playback command to the Music app until the call
    /// returns: it would come between the steps.
    ///
    /// # Errors
    ///
    /// An empty list and a list of more than [`MAX_QUEUE_SONGS`] songs fail
    /// with [`Error::InvalidArgument`] with [`Argument::Songs`], and a
    /// `start` that is not in the list with [`Argument::StartIndex`]. The
    /// list is checked first. Nothing is sent then. The ids are not
    /// checked.
    ///
    /// A step that the device does not run fails with
    /// [`Error::CommandFailed`], and the later steps are not sent. For
    /// these steps, a send error that is only in the `commandResult` field
    /// of the answer also counts; it is then the `send_error` of the
    /// error. The queue is not set back. The state of the device then:
    ///
    /// - Step 1 fails: what the device did is not known.
    /// - Step 2 fails: the Music app has stopped and its old queue is gone. A list with one song id
    ///   that the device does not know gives `handler_status` 2. A list with a known id and then an
    ///   unknown one gave no error. With a user of the device who has no Apple Music subscription,
    ///   this step gave `handler_status` 104.
    /// - A move fails: the new queue is set and the Music app is paused on the first song, or on a
    ///   song before the start song when an earlier move worked. A move that is still refused after
    ///   the last try gives `send_error` 7.
    /// - Step 4 fails: the Music app is paused on the start song.
    ///
    /// Each step can also fail as [`request`](Self::request) does. After
    /// [`Error::NoAnswer`] the step may still have run.
    /// [`Error::is_not_sent`] is about the failing step only: the steps
    /// before it were sent. If the returned future is dropped, the steps
    /// that were sent stay in effect.
    ///
    /// # Not known
    ///
    /// The call was tested on an Apple TV 4K with tvOS 27.3.1, also right
    /// after a restart and while the Music app did not run. The device
    /// did not check the album id: the songs also played with the id of
    /// another album. Not tested: other tvOS versions.
    pub async fn play_apple_music_songs(&self, songs: &AppleMusicSongs<'_>) -> Result<(), Error> {
        songs.check()?;
        let play = songs.start == 0;
        self.run_music_command(&mut messages::prepare_for_set_queue())
            .await?;
        self.run_music_command(&mut messages::set_music_queue(
            songs.songs,
            songs.album,
            play,
        ))
        .await?;
        if play {
            return Ok(());
        }
        // The check keeps `start` below `MAX_QUEUE_SONGS`.
        let start = i32::try_from(songs.start).unwrap_or(i32::MAX);
        let mut moves = Moves::new(start);
        while let Some((wait, offset)) = moves.next() {
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            let mut msg = messages::for_music(messages::play_queue_offset(offset));
            moves.answered(offset, self.command_answer(&mut msg).await?)?;
        }
        let mut play = messages::for_music(messages::command(Command::Play));
        self.run_music_command(&mut play).await
    }

    /// Sets the volume, 0.0 to 1.0, of one output device. UIDs are in [`Volume::outputs`].
    /// NaN gives [`Error::InvalidArgument`]; other values are limited to 0.0 to 1.0.
    /// The call does not wait for an answer, so `Ok` only means that the
    /// message was queued. An answer of the device goes to
    /// [`messages`](Self::messages).
    pub async fn set_output_volume(&self, uid: &str, volume: f32) -> Result<(), Error> {
        let volume = crate::volume_level(volume)?;
        self.send_with_id(&messages::set_volume(volume, uid)).await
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
    /// The device gets the rest of the queued messages, then the connection
    /// state `Disconnected`, then TEARDOWN. The drop of the last clone sends
    /// the same.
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
                .queue(&self.button.event(false), Answer::None, true);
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

/// Tracks the wait of the first now playing value for the state that the
/// device sends at connect, see [`State::first_ready`].
struct FirstValue {
    /// The first value was not sent yet.
    pending: bool,
    /// Identifier of the `CLIENT_UPDATES_CONFIG` request at connect. The
    /// device sends its state before the reply.
    updates_id: Option<RequestId>,
    /// The reply to `updates_id` came.
    updates_answered: bool,
    /// Identifier of the last item request for a player without an item.
    item_id: Option<RequestId>,
    /// The reply to `item_id` came.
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
    /// Display name and identifier of the origin of the player path: the
    /// name from the device info of the connect and a number made one time
    /// for the connection. `None` until the device info came.
    origin: Option<(String, i32)>,
    /// Path of the active player, as stored for the clients.
    path: Option<PlayerPathBytes>,
    /// `active_player_version` that `path` was built for.
    path_version: Option<u64>,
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
                updates_id: None,
                updates_answered: false,
                item_id: None,
                item_answered: false,
            },
            volume_changed: false,
            volume_query: false,
            origin: None,
            path: None,
            path_version: None,
        }
    }

    /// Updates the state. Call [`publish`](Self::publish) after a batch of messages.
    fn apply(&mut self, env: &Envelope) {
        match self.now_playing.apply(env) {
            Ok(changed) => self.now_playing_changed |= changed,
            Err(err) => tracing::debug!(%err, kind = env.kind(), "invalid now playing message"),
        }
        if self.first.pending
            && let Some(id) = RequestId::parse(env)
        {
            if self.first.updates_id == Some(id) {
                self.first.updates_answered = true;
            } else if self.first.item_id == Some(id) {
                self.first.item_answered = true;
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

    /// Builds the path of the active player if the active player changed
    /// since the last build, and stores it for the clients. True if it was
    /// built. Call it before [`publish`](Self::publish), so a caller that
    /// sees a new now playing value also gets the path of that value.
    fn store_path(&mut self, shared: &Shared) -> bool {
        let Some((name, identifier)) = &self.origin else {
            return false;
        };
        let version = self.now_playing.active_player_version();
        if self.path_version == Some(version) {
            return false;
        }
        self.path_version = Some(version);
        let player = self.now_playing.active_player();
        self.path = player.and_then(|player| PlayerPathBytes::new(name, *identifier, player));
        if player.is_some() && self.path.is_none() {
            tracing::debug!("player path too large, not sent");
        }
        shared.set_player_path(self.path.clone());
        true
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
    /// work buffer. The queue requests carry the path that
    /// [`store_path`](Self::store_path) built last.
    fn send_requests(&mut self, stream: &mut DataStream, buf: &mut BytesMut) {
        // Pushed items often lack languages, chapters and next items.
        if self.item_changed() {
            buf.clear();
            let msg = with_request_id(messages::playback_queue_details(QUEUE_LENGTH));
            encode_new_with_path(&msg, RequestId::new(), self.path.as_ref(), buf);
            stream.send(buf);
        }
        // A new connection gets no item for a paused player in the background.
        // Also asked later, when the active player has no item.
        if self.item_missing() {
            buf.clear();
            let id = RequestId::new();
            // Only the answer to the last item request counts for the first value.
            self.first.item_id = Some(id);
            self.first.item_answered = false;
            let msg = with_request_id(messages::playback_queue_item());
            encode_new_with_path(&msg, id, self.path.as_ref(), buf);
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
    /// the reply to the updates request came, and the active player has its
    /// item or the reply to the last item request came.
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

/// Runs the session. A clean end sends the `Disconnected` state and
/// TEARDOWN and closes the connections.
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
                // The path first, so a caller that sees the new state gets
                // its path. Before the replies, so a caller sees the new state.
                state.store_path(shared);
                state.publish();
                #[allow(
                    clippy::iter_with_drain,
                    reason = "`drain` keeps the capacity for the next read"
                )]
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
                    // Tells the device that the client leaves, after the
                    // rest of the outbox and in the same write.
                    details.clear();
                    encode_new(&messages::disconnected(), None, &mut details);
                    conns.stream.send(&details);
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
    if let Some(id) = RequestId::parse(&env) {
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
    use prost::Message as _;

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

    /// An answer with only the nested send error `error`.
    const fn nested(error: i32) -> CommandAnswer {
        CommandAnswer {
            send_error: 0,
            handler_status: 0,
            nested_send_error: error,
        }
    }

    /// Runs the moves to the song `start`. The answers to the moves are
    /// `answers`, then answers without an error. Returns the result, and
    /// the queue offset of each move with the sum of the waits before it
    /// in milliseconds.
    fn moves(start: i32, answers: &[CommandAnswer]) -> (Result<(), Error>, Vec<(i32, u128)>) {
        let mut answers = answers.iter().copied();
        let mut moves = Moves::new(start);
        let (mut sent, mut time) = (Vec::new(), Duration::ZERO);
        while let Some((wait, offset)) = moves.next() {
            time += wait;
            sent.push((offset, time.as_millis()));
            if let Err(err) = moves.answered(offset, answers.next().unwrap_or_default()) {
                return (Err(err), sent);
            }
        }
        (Ok(()), sent)
    }

    /// The moves add up to the start index. One move is at most 50 songs.
    /// The first move is sent at once, each later one 300 ms after the
    /// answer of the one before.
    #[test]
    fn moves_are_300_ms_apart() {
        let (result, sent) = moves(2, &[]);
        assert!(result.is_ok());
        assert_eq!(sent, [(2, 0)]);
        let (result, sent) = moves(5, &[]);
        assert!(result.is_ok());
        assert_eq!(sent, [(5, 0)]);
        let (result, sent) = moves(50, &[]);
        assert!(result.is_ok());
        assert_eq!(sent, [(50, 0)]);
        let (result, sent) = moves(60, &[]);
        assert!(result.is_ok());
        assert_eq!(sent, [(50, 0), (10, 300)]);
        let (result, sent) = moves(100, &[]);
        assert!(result.is_ok());
        assert_eq!(sent, [(50, 0), (50, 300)]);
        let (result, sent) = moves(499, &[]);
        assert!(result.is_ok());
        let mut expected: Vec<_> = (0..9).map(|i| (50, i * 300)).collect();
        expected.push((49, 2700));
        assert_eq!(sent, expected);
        // No move for the first song.
        assert_eq!(moves(0, &[]).1, []);
    }

    /// A move with the nested send error 7 is sent again after 300 ms, at
    /// most 10 times in one call. A move with another error is not.
    #[test]
    fn refused_move_is_sent_again() {
        let failed = |result: Result<(), Error>| match result {
            Err(Error::CommandFailed {
                send_error,
                handler_status,
            }) => (send_error, handler_status),
            other => panic!("{other:?}"),
        };

        let (result, sent) = moves(3, &[nested(7)]);
        assert!(result.is_ok());
        assert_eq!(sent, [(3, 0), (3, 300)]);

        // The refused second move, as on the device.
        let (result, sent) = moves(60, &[nested(0), nested(7)]);
        assert!(result.is_ok());
        assert_eq!(sent, [(50, 0), (10, 300), (10, 600)]);

        // Always refused: the first try and 10 more.
        let (result, sent) = moves(3, &[nested(7); 12]);
        assert_eq!(failed(result), (7, 0));
        let expected: Vec<_> = (0..11).map(|i| (3, i * 300)).collect();
        assert_eq!(sent, expected);

        // The moves of one call share the limit: 6 more tries for the
        // first move, 4 for the second.
        let mut answers = [nested(7); 12];
        answers[6] = nested(0);
        let (result, sent) = moves(60, &answers);
        assert_eq!(failed(result), (7, 0));
        let mut expected: Vec<_> = (0..7).map(|i| (50, i * 300)).collect();
        expected.extend((7..12).map(|i| (10, i * 300)));
        assert_eq!(sent, expected);

        // Another nested error.
        let (result, sent) = moves(60, &[nested(10)]);
        assert_eq!(failed(result), (10, 0));
        assert_eq!(sent, [(50, 0)]);
        // A send error of the answer itself, also with the value 7.
        let own = CommandAnswer {
            send_error: 7,
            handler_status: 0,
            nested_send_error: 7,
        };
        let (result, sent) = moves(3, &[own]);
        assert_eq!(failed(result), (7, 0));
        assert_eq!(sent.len(), 1);
        // A handler status.
        let status = CommandAnswer {
            send_error: 0,
            handler_status: 404,
            nested_send_error: 0,
        };
        let (result, sent) = moves(3, &[status]);
        assert_eq!(failed(result), (0, 404));
        assert_eq!(sent.len(), 1);
        // The nested send error 7 with a handler status.
        let both = CommandAnswer {
            send_error: 0,
            handler_status: 2,
            nested_send_error: 7,
        };
        let (result, sent) = moves(3, &[both]);
        assert_eq!(failed(result), (7, 2));
        assert_eq!(sent.len(), 1);
    }

    /// The nested send error counts only when it is asked for, and the
    /// send error of the answer comes first.
    #[test]
    fn command_answer_check() {
        assert!(CommandAnswer::default().check(true).is_ok());
        assert!(nested(7).check(false).is_ok());
        assert!(matches!(
            nested(7).check(true),
            Err(Error::CommandFailed {
                send_error: 7,
                handler_status: 0
            })
        ));
        let both = CommandAnswer {
            send_error: 1,
            handler_status: 2,
            nested_send_error: 7,
        };
        for with_nested in [false, true] {
            assert!(matches!(
                both.check(with_nested),
                Err(Error::CommandFailed {
                    send_error: 1,
                    handler_status: 2
                })
            ));
        }
        let own = CommandAnswer {
            send_error: 1,
            handler_status: 0,
            nested_send_error: 7,
        };
        assert!(matches!(
            own.check(true),
            Err(Error::CommandFailed {
                send_error: 1,
                handler_status: 0
            })
        ));
        // The handler status of the answer stays.
        let with_status = CommandAnswer {
            send_error: 0,
            handler_status: 2,
            nested_send_error: 7,
        };
        assert!(matches!(
            with_status.check(true),
            Err(Error::CommandFailed {
                send_error: 7,
                handler_status: 2
            })
        ));
        assert!(nested(7).is_refused());
        assert!(!nested(10).is_refused());
        assert!(!both.is_refused());
        assert!(!with_status.is_refused());
    }

    #[test]
    fn apple_music_songs_check() {
        let ids = [1; MAX_QUEUE_SONGS + 1];
        let songs = |count, start| {
            let mut songs = AppleMusicSongs::new(&ids[..count]);
            songs.start = start;
            songs.check()
        };
        assert!(songs(1, 0).is_ok());
        assert!(songs(MAX_QUEUE_SONGS, MAX_QUEUE_SONGS - 1).is_ok());
        let argument = |result| match result {
            Err(Error::InvalidArgument(argument)) => argument,
            other => panic!("{other:?}"),
        };
        assert_eq!(argument(songs(0, 0)), Argument::Songs);
        // The song list is checked first.
        assert_eq!(argument(songs(MAX_QUEUE_SONGS + 1, 600)), Argument::Songs);
        assert_eq!(argument(songs(3, 3)), Argument::StartIndex);
        assert_eq!(argument(songs(3, usize::MAX)), Argument::StartIndex);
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

    /// Identifiers of the updates request and of item requests.
    const UPDATES: RequestId = RequestId([1; 16]);
    const ITEM: RequestId = RequestId([2; 16]);
    const OLD_ITEM: RequestId = RequestId([3; 16]);

    fn env<P: Payload>(payload: &P, id: Option<RequestId>) -> Envelope {
        let mut buf = BytesMut::new();
        encode_new(payload, id, &mut buf);
        frames(buf.freeze()).next().unwrap().unwrap()
    }

    /// A state after the updates request with the identifier [`UPDATES`].
    fn state() -> (State, watch::Receiver<NowPlaying>) {
        let (np_tx, np_rx) = watch::channel(NowPlaying::default());
        let (volume_tx, _) = watch::channel(Volume::default());
        let (recording_tx, _) = watch::channel(0);
        let mut state = State::new(np_tx, volume_tx, recording_tx);
        state.first.updates_id = Some(UPDATES);
        (state, np_rx)
    }

    /// Sends the requests of the task and returns them.
    fn sent_requests(state: &mut State) -> Vec<Envelope> {
        use ratv_airplay::keys::{Side, data_stream};

        let secret = ratv_hap::SharedSecret::from_bytes(&[7; 32]);
        let mut stream = DataStream::new(data_stream(&secret, 1, Side::Client), 1);
        let mut device = DataStream::new(data_stream(&secret, 1, Side::Device), 1);
        state.send_requests(&mut stream, &mut BytesMut::new());
        let mut sent = Vec::new();
        if stream.has_transmit() {
            device
                .receive_buffer(1 << 16)
                .extend_from_slice(&stream.take_transmit());
            while let Some(data) = device.poll().unwrap() {
                sent.extend(frames(data).map(Result::unwrap));
            }
        }
        sent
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
        env(&proto::ClientUpdatesConfigMessage::default(), Some(UPDATES))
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
        // The item request of the task has a UUID identifier, a unique
        // identifier and a `requestID`, and its answer is the one that counts.
        let sent = sent_requests(&mut state);
        let [request] = sent.as_slice() else {
            panic!("{sent:?}");
        };
        let id = RequestId::parse(request).unwrap();
        assert_eq!(state.first.item_id, Some(id));
        assert_eq!(request.identifier(), Some(id.text().as_str()));
        assert_ne!(request.unique_identifier(), request.identifier());
        let item: proto::PlaybackQueueRequestMessage = request.payload().unwrap();
        assert_eq!(item.request_id.as_ref().map(String::len), Some(36));
        // An answer to an older item request does not count, and neither
        // does an identifier that is no UUID.
        state.apply(&env(&proto::SetStateMessage::default(), Some(OLD_ITEM)));
        let header = Header {
            identifier: Some("item"),
            unique_identifier: None,
        };
        let mut buf = BytesMut::new();
        encode(&proto::SetStateMessage::default(), header, &mut buf);
        state.apply(&frames(buf.freeze()).next().unwrap().unwrap());
        state.publish();
        assert!(!rx.has_changed().unwrap());
        state.apply(&env(&proto::SetStateMessage::default(), Some(id)));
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
        state.first.item_id = Some(ITEM);
        state.apply(&env(&proto::SetStateMessage::default(), Some(ITEM)));
        state.publish();
        assert!(!rx.has_changed().unwrap());
        state.apply(&updates_reply());
        state.publish();
        assert!(rx.has_changed().unwrap());
        assert_eq!(rx.borrow().app.as_deref(), Some("com.apple.TVMusic"));
    }

    /// A second item request makes the first value wait for its answer.
    #[test]
    fn first_value_waits_for_the_last_item_request() {
        let (mut state, rx) = state();
        paused_without_item(&mut state);
        let first = RequestId::parse(&sent_requests(&mut state)[0]).unwrap();
        state.apply(&env(&proto::SetStateMessage::default(), Some(first)));
        assert!(state.first.item_answered);
        // Another app without an item becomes active.
        let path = player_path("other");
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
        let second = RequestId::parse(&sent_requests(&mut state)[0]).unwrap();
        assert_ne!(second, first);
        assert!(!state.first.item_answered);
        state.apply(&updates_reply());
        state.publish();
        assert!(!rx.has_changed().unwrap());
        state.apply(&env(&proto::SetStateMessage::default(), Some(second)));
        state.publish();
        assert!(rx.has_changed().unwrap());
        assert_eq!(rx.borrow().app.as_deref(), Some("other"));
    }

    /// The answers are matched in upper and lower case.
    #[test]
    fn first_value_takes_a_lower_case_identifier() {
        let (mut state, rx) = state();
        let lower = UPDATES.text().as_str().to_ascii_lowercase();
        let header = Header {
            identifier: Some(&lower),
            unique_identifier: None,
        };
        let mut buf = BytesMut::new();
        encode(
            &proto::ClientUpdatesConfigMessage::default(),
            header,
            &mut buf,
        );
        state.apply(&frames(buf.freeze()).next().unwrap().unwrap());
        state.publish();
        assert!(rx.has_changed().unwrap());
    }

    /// The path is built when the active player changed, not on each read.
    #[test]
    fn path_is_built_only_for_a_new_active_player() {
        let (mut state, _rx) = state();
        let shared = Shared::default();
        // Before the device info of the connect: no origin, no path.
        paused_without_item(&mut state);
        assert!(!state.store_path(&shared));
        assert_eq!(shared.player_path(), None);

        state.origin = Some(("TV".to_owned(), 0x4142_4344));
        assert!(state.store_path(&shared));
        let path = shared.player_path().unwrap();
        assert_eq!(state.path.as_ref(), Some(&path));
        let decoded = proto::PlayerPath::decode(path.as_bytes()).unwrap();
        let origin = decoded.origin.unwrap();
        assert_eq!(origin.r#type, Some(2));
        assert_eq!(origin.display_name.as_deref(), Some("TV"));
        assert_eq!(origin.identifier, Some(0x4142_4344));
        assert_eq!(decoded.client, player_path("com.apple.TVMusic").client);
        assert_eq!(decoded.player, None);

        // A read that leaves the active player as it is builds no path.
        assert!(!state.store_path(&shared));
        state.apply(&env(
            &proto::SetStateMessage {
                player_path: Some(player_path("com.apple.TVMusic")),
                playback_state: Some(proto::playback_state::Enum::Playing as i32),
                ..Default::default()
            },
            None,
        ));
        // A message of an app that is not active.
        state.apply(&env(
            &proto::SetStateMessage {
                player_path: Some(player_path("other")),
                ..Default::default()
            },
            None,
        ));
        assert!(!state.store_path(&shared));
        assert_eq!(shared.player_path(), Some(path.clone()));

        // Another active app: a new path.
        state.apply(&env(
            &proto::SetNowPlayingClientMessage {
                client: player_path("other").client,
            },
            None,
        ));
        assert!(state.store_path(&shared));
        let other = shared.player_path().unwrap();
        assert_ne!(other, path);
        let decoded = proto::PlayerPath::decode(other.as_bytes()).unwrap();
        assert_eq!(decoded.client, player_path("other").client);

        // No active app: no path.
        state.apply(&env(
            &proto::RemoveClientMessage {
                client: player_path("other").client,
            },
            None,
        ));
        assert!(state.store_path(&shared));
        assert_eq!(shared.player_path(), None);
        assert_eq!(state.path, None);

        // A path over the size limit is not kept.
        state.origin = Some(("n".repeat(13_000), 1));
        state.apply(&env(
            &proto::SetNowPlayingClientMessage {
                client: player_path("com.apple.TVMusic").client,
            },
            None,
        ));
        assert!(state.store_path(&shared));
        assert_eq!(shared.player_path(), None);
    }

    #[test]
    fn request_id_text_and_parse() {
        let id = RequestId::new();
        let text = id.text();
        assert_eq!(text.as_str().len(), 36);
        assert_eq!(text.as_str(), text.as_str().to_ascii_uppercase());
        assert_eq!(format!("{id:?}"), text.as_str());
        assert_ne!(RequestId::new(), id);
        let reply = env(&proto::SetStateMessage::default(), Some(id));
        assert_eq!(RequestId::parse(&reply), Some(id));
        assert_eq!(
            RequestId::parse(&env(&proto::SetStateMessage::default(), None)),
            None
        );
        // Each message has its own unique identifier.
        let other = env(&proto::SetStateMessage::default(), Some(id));
        assert_eq!(reply.unique_identifier().map(str::len), Some(36));
        assert_ne!(reply.unique_identifier(), other.unique_identifier());
        assert_ne!(reply.unique_identifier(), reply.identifier());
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
