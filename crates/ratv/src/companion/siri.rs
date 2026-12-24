//! Siri over Companion, as the iPhone remote sends it.

use std::sync::atomic::Ordering;
use std::time::Duration;

use ratv_companion::message::{AttentionState, SiriAudio, SiriStart, SiriStop};
use tokio::time::Instant;

use super::Client;
use super::client::{ButtonHold, PendingReply};
use crate::{Argument, Error};

/// Packets in one audio event: 100 ms, as the iPhone sends.
const PACKETS_PER_EVENT: usize = 5;
/// Audio length of one packet.
const PACKET: Duration = Duration::from_millis(20);
/// PCM samples in one packet.
const FRAME: usize = 320;
/// `push_pcm` needs the frame size of `ratv_mrp::VoiceEncoder`.
#[cfg(feature = "opus")]
const _: () = assert!(FRAME == ratv_mrp::messages::VOICE_FRAMES as usize);
/// Entry of `Siri::levels` for a packet from [`Siri::send`]: its event gets
/// the gain of [`Siri::set_gain`].
const USE_GAIN: u64 = u64::MAX;

/// Options for [`Client::start_siri`].
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct SiriOptions {
    /// Also send `_pttEligible` as boolean true with start and stop, as tvOS
    /// does when it is the sender. Off by default: the iPhone remote does not
    /// send it, and the device answers Siri without it.
    pub ptt_flags: bool,
}

/// Sum of squares and number of the PCM samples in the frame that is not
/// full yet.
#[cfg(feature = "opus")]
#[derive(Default)]
struct PartFrame {
    squares: u64,
    samples: usize,
}

/// Siri listening to voice input, from [`Client::start_siri`].
///
/// The Siri key is held down while this exists, around the Siri session, as
/// the iPhone remote holds it.
/// Audio is sent in events of 100 ms, no faster than real time. Each event
/// carries the level of its audio, see [`set_gain`](Self::set_gain).
/// After the session ended, see [`ended`](Self::ended), more audio is not
/// sent.
/// Siri is released when this is dropped, but call [`finish`](Self::finish)
/// to send the rest of the audio and to know whether the start or the release
/// failed. The release is the Siri key up and then `_siriStop`. After the
/// session ended, only the key up is sent.
/// It holds a [`Client`] clone, so dropping the other clones does not stop the connection.
#[must_use = "Siri stays active until `finish` is called or this is dropped"]
pub struct Siri {
    client: Client,
    ptt_flags: bool,
    /// Packets that are not sent yet, one after the other, from `sent_bytes`.
    data: Vec<u8>,
    /// Sizes of the packets in `data`, from `sent_sizes`.
    sizes: Vec<u16>,
    /// Bytes of `data` that are sent.
    sent_bytes: usize,
    /// Entries of `sizes` that are sent.
    sent_sizes: usize,
    /// One entry for each entry of `sizes`: the sum of the squares of the PCM
    /// samples of the packet, or [`USE_GAIN`].
    levels: Vec<u64>,
    /// Level of the events of packets from [`Siri::send`].
    gain: f32,
    #[cfg(feature = "opus")]
    /// Boxed because it is large.
    encoder: Option<Box<ratv_mrp::VoiceEncoder>>,
    /// Sum of squares and count of the samples that `encoder` keeps for its
    /// next frame.
    #[cfg(feature = "opus")]
    part: PartFrame,
    /// Packets sent.
    packets: u32,
    /// Earliest time to send the next event.
    next: Option<Instant>,
    /// The Siri key, held down until the release. Its drop queues the key up.
    key: Option<ButtonHold>,
    /// The `_siriStart` request, until its answer is read or its time limit
    /// passed.
    start: Option<PendingReply>,
    /// Why the start failed.
    start_error: Option<Error>,
    /// True if `_siriStop` was removed from the outbox at its time limit. The
    /// drop then queues it again, unless the session has ended.
    stop_again: bool,
    /// When [`Client::start_siri`] was called.
    begin: Instant,
    /// [`Client::siri_endpoints`] before the start, or at the last
    /// [`Event::SiriEndpoint`](super::Event::SiriEndpoint) before the first
    /// audio, to see a new endpoint.
    endpoints: u32,
    /// [`Client::siri_stops`] before the start, to see a Menu key that ended
    /// the session.
    stops: u32,
    /// True after [`Event::SiriEndpoint`](super::Event::SiriEndpoint) once
    /// audio was sent, and after a Menu key ended the session.
    ended: bool,
}

impl Client {
    /// Holds Siri. Send the audio with [`Siri::send`] or `Siri::push_pcm`
    /// (feature `opus`), then release Siri with [`Siri::finish`].
    ///
    /// Sends what the iPhone remote sends for its side button: a click of
    /// the Siri key in one message (`_hidC` with `_hBtS` 0), the press of the
    /// Siri key, and then `_siriStart`. It waits for the answers to the two
    /// key messages, at most [`ClientOptions::timeout`](crate::ClientOptions::timeout)
    /// in total. It does not wait for the answer to `_siriStart`. When the
    /// device answers `_siriStart` with an error, or does not answer in
    /// time, the next [`Siri::send`], `Siri::push_pcm` or [`Siri::finish`]
    /// fails with that error.
    ///
    /// Fails with [`Error::SiriDisabled`] if Siri is off in the device settings,
    /// and with [`Error::SiriActive`] while another [`Siri`] exists. On a
    /// closed connection, this call fails with [`Error::Closed`]. Sending
    /// fails with it too, unless the session ended before. These three
    /// checks send nothing.
    ///
    /// Fails with [`Error::SiriAsleep`] if the last power state is
    /// [`AttentionState::Asleep`] (see
    /// [`last_power_state`](Self::last_power_state)): the Siri key is
    /// clicked, pressed and released, and no `_siriStart` is sent. This call
    /// then also waits for the answer to the key release, so it can take two
    /// times the timeout. Right after a wake the last state can still be
    /// asleep, so wait for the awake state first, for example for an
    /// [`Event::SystemStatus`](super::Event::SystemStatus).
    ///
    /// When a key message fails, this call fails with that error and sends
    /// no `_siriStart`. The key release is queued, unless the press was not
    /// sent. It is also queued when the returned future is dropped. When
    /// `_siriStart` cannot be queued ([`Error::QueueFull`],
    /// [`Error::Closed`]), this call fails with that error, and the key
    /// release is queued.
    pub async fn start_siri(&self, options: &SiriOptions) -> Result<Siri, Error> {
        // The last value of a closed connection would give `SiriDisabled`.
        if !self.is_connected() {
            return Err(Error::Closed);
        }
        if self.siri_enabled() == Some(false) {
            return Err(Error::SiriDisabled);
        }
        if self.siri_active().swap(true, Ordering::AcqRel) {
            return Err(Error::SiriActive);
        }
        let begin = Instant::now();
        // Releases Siri and the flag if the start fails or the future is dropped.
        let mut siri = Siri {
            client: self.clone(),
            ptt_flags: options.ptt_flags,
            data: Vec::new(),
            sizes: Vec::new(),
            sent_bytes: 0,
            sent_sizes: 0,
            levels: Vec::new(),
            gain: 1.0,
            #[cfg(feature = "opus")]
            encoder: None,
            #[cfg(feature = "opus")]
            part: PartFrame::default(),
            packets: 0,
            next: None,
            key: None,
            start: None,
            start_error: None,
            stop_again: false,
            begin,
            endpoints: self.siri_endpoints(),
            stops: self.siri_stops(),
            ended: false,
        };
        // Read before the key messages: they can wake the device.
        let asleep = self.last_power_state() == AttentionState::Asleep;
        // If it fails or the future is dropped, the hold inside queues the
        // key up, unless the press was not sent.
        let key = self.press_siri_key().await?;
        if asleep {
            // The iPhone remote sends the key and no Siri session.
            key.release().await?;
            tracing::debug!(parent: self.span(), elapsed = ?begin.elapsed(), "Siri not started, the device is asleep");
            return Err(Error::SiriAsleep);
        }
        // From here on, the drop of `siri` queues the key up.
        siri.key = Some(key);
        let start = self.request_later(&SiriStart {
            ptt_flags: options.ptt_flags,
        })?;
        self.owe_siri_stop(options.ptt_flags);
        siri.start = Some(start);
        tracing::debug!(parent: self.span(), elapsed = ?begin.elapsed(), ptt_flags = options.ptt_flags, "Siri started");
        Ok(siri)
    }
}

/// Checks at compile time that [`Siri`] can move to another task.
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<Siri>();
};

impl Siri {
    /// Sends one Opus packet of 20 ms, 16 kHz, mono.
    /// Send one packet every 20 ms. A packet over 65535 bytes gives
    /// [`Error::InvalidArgument`]. On a closed connection, fails with
    /// [`Error::Closed`], unless the session ended before (see
    /// [`ended`](Self::ended)).
    /// When the start failed (an error answer to `_siriStart`,
    /// [`Error::NoAnswer`] or [`Error::SendTimeout`] after its time limit, or
    /// a connection that closed), this call and each later one fails with
    /// that error, and the audio is dropped. Call [`finish`](Self::finish)
    /// then.
    /// On [`Error::QueueFull`] the packet is kept and sent with the next
    /// call; do not send it again. It is also kept if the returned future is
    /// dropped.
    /// The event of the packet carries the level of
    /// [`set_gain`](Self::set_gain), or 1.0.
    /// Takes a slice, not `Bytes` as `mrp::Siri::send`: the packet is copied
    /// into one buffer with the other packets that are not sent yet.
    pub async fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
        let size = packet_size(packet)?;
        if self.check_ended() {
            return Ok(());
        }
        // Without this check, this returns `Ok` until enough packets for one
        // event are kept.
        if !self.client.is_connected() {
            return Err(Error::Closed);
        }
        self.check_start()?;
        self.data.extend_from_slice(packet);
        self.sizes.push(size);
        self.levels.push(USE_GAIN);
        self.send_events(false).await
    }

    /// Sends signed 16-bit, 16 kHz, mono PCM in chunks of any size.
    /// Do not mix with [`send`](Self::send). On a closed connection, fails
    /// with [`Error::Closed`], unless the session ended before. When the
    /// start failed, fails with that error as [`send`](Self::send) does.
    /// On [`Error::QueueFull`] the audio is kept and sent with the next call;
    /// do not push it again. It is also kept if the returned future is
    /// dropped.
    /// Each event carries the level of its samples: their root mean square,
    /// where 1.0 is full scale.
    #[cfg(feature = "opus")]
    pub async fn push_pcm(&mut self, pcm: &[i16]) -> Result<(), Error> {
        if self.check_ended() {
            return Ok(());
        }
        // Without this check, this returns `Ok` until enough packets for one
        // event are kept.
        if !self.client.is_connected() {
            return Err(Error::Closed);
        }
        self.check_start()?;
        let mut result = Ok(());
        let encoder = self.encoder.get_or_insert_with(Box::default);
        let (data, sizes, levels) = (&mut self.data, &mut self.sizes, &mut self.levels);
        let part = &mut self.part;
        // Samples of `pcm` that are in no packet yet.
        let mut rest = pcm;
        let pushed = encoder.push(pcm, |p| {
            // The frame of this packet: the samples kept before and the next
            // ones of `pcm`.
            let (frame, tail) = rest.split_at((FRAME - part.samples).min(rest.len()));
            rest = tail;
            let squares = std::mem::take(part).squares + sum_squares(frame);
            if result.is_ok() {
                result = keep(data, sizes, levels, p, squares);
            }
        });
        if let Err(err) = pushed {
            // The encoder dropped the samples of its next frame.
            *part = PartFrame::default();
            return Err(err.into());
        }
        part.squares += sum_squares(rest);
        part.samples += rest.len();
        result?;
        self.send_events(false).await
    }

    /// Sets the level of the audio events that are sent after this call, for
    /// packets from [`send`](Self::send): 0.0 is silence, 1.0 is full scale.
    /// A value below 0.0 counts as 0.0, a value above 1.0 as 1.0, and NaN as
    /// 1.0. Without this call the level is 1.0. The iPhone remote sends the
    /// level of its microphone for the 100 ms of each event, as a linear
    /// value (10^(dB/20)).
    ///
    /// Events of audio from `push_pcm` carry the level of their samples.
    pub const fn set_gain(&mut self, gain: f32) {
        self.gain = if gain.is_nan() {
            1.0
        } else {
            // `+ 0.0` turns -0.0 into 0.0.
            gain.clamp(0.0, 1.0) + 0.0
        };
    }

    /// Sends the rest of the audio and releases Siri. The device then answers.
    /// Audio goes out no faster than real time, so this waits until the kept
    /// audio is sent, usually less than 100 ms.
    ///
    /// The release is the Siri key up and then `_siriStop`, as the iPhone
    /// remote sends them. This waits for the answer to each, so it can take
    /// two times [`ClientOptions::timeout`](crate::ClientOptions::timeout) more. When
    /// the key up fails, `_siriStop` is still sent.
    ///
    /// When the start failed (see [`send`](Self::send)), the rest of the
    /// audio is not sent, Siri is released, and this fails with the start
    /// error, unless the release fails. No `_siriStop` is sent for a
    /// `_siriStart` that was not sent ([`Error::is_not_sent`]). This call
    /// does not wait for an answer to `_siriStart` that has not come.
    ///
    /// Fails with [`Error::SiriNoAudio`] if no audio was sent, for example
    /// because none was given, and with [`Error::Closed`] on a closed
    /// connection. If a release message gets [`Error::SendTimeout`], it is
    /// still sent later; `_siriStop` only if the session has not ended.
    /// Fails with [`Error::QueueFull`] if the outbox is full: the rest of the
    /// audio is not sent, and Siri is released.
    ///
    /// The result is the first of: an error of the audio; the first error of
    /// a release message; the start error; `Ok` after the session ended;
    /// [`Error::SiriNoAudio`]; `Ok`.
    ///
    /// After the session ended (see [`ended`](Self::ended)), only the Siri
    /// key up is sent, no `_siriStop`, and this does not fail with
    /// [`Error::Closed`] for it: the session is over on the device.
    ///
    /// On tvOS 27.2.1, when the device stopped recording before the release,
    /// Siri answered, but then the dimmed Siri layer stayed on the screen for
    /// some minutes and no remote could navigate in the app. Control Center
    /// still worked. This also happened without a release, and with Apple's
    /// Siri Remote held past the end of listening. To avoid it, call this
    /// before the device stops recording. Pressing Siri and then Back twice
    /// removed the Siri layer.
    ///
    /// Keep the connection open until the device has answered, for example
    /// for 20 s: the answer can take some seconds. On tvOS 27.2.1, when the
    /// connection closed a few seconds after `finish`, Siri did not answer.
    pub async fn finish(mut self) -> Result<(), Error> {
        // First, so a connection that closed after the session ended is not
        // taken for a start error.
        self.check_ended();
        if self.check_start().is_ok() {
            #[cfg(feature = "opus")]
            if let Some(encoder) = &mut self.encoder {
                let mut result = Ok(());
                let (data, sizes, levels) = (&mut self.data, &mut self.sizes, &mut self.levels);
                // The silence that fills the frame adds nothing to the sum.
                let squares = std::mem::take(&mut self.part).squares;
                encoder.flush(|p| {
                    if result.is_ok() {
                        result = keep(data, sizes, levels, p, squares);
                    }
                })?;
                result?;
            }
            self.send_events(true).await?;
        }
        // The key up first, then `_siriStop`, as the iPhone remote sends them.
        // A key up that was not sent in time is queued again when `release`
        // returns, so it stays before `_siriStop`.
        let key = match self.key.take() {
            Some(key) => key.release().await,
            None => Ok(()),
        };
        // A key up that was not sent in time ends after the time limit of
        // the start, so a start that was not sent is seen before `_siriStop`.
        let _ = self.check_start();
        let stop = self.stop().await;
        // An error answer to the start that came during the release.
        let start = self.check_start();
        tracing::debug!(
            parent: self.client.span(),
            elapsed = ?self.begin.elapsed(),
            packets = self.packets,
            ended = self.ended,
            "Siri released"
        );
        match key {
            // The session is over on the device.
            Err(Error::Closed) if self.ended => {}
            key => key?,
        }
        stop?;
        start?;
        if self.ended {
            return Ok(());
        }
        if self.packets == 0 {
            return Err(Error::SiriNoAudio);
        }
        Ok(())
    }

    /// Sends `_siriStop` and waits for the answer, if this side has to send
    /// it: not after the session ended, and not when `_siriStart` was not
    /// sent. When a Menu key takes the stop at the same time, the session
    /// counts as ended.
    async fn stop(&mut self) -> Result<(), Error> {
        // Takes the owed stop when an endpoint ended the session.
        self.check_ended();
        let Some(ptt_flags) = self.client.take_siri_stop() else {
            // Taken before: by this side for an endpoint or for a start that
            // was not sent, or by a Menu key, which sent `_siriStop`.
            if !self.start_not_sent() {
                self.ended = true;
            }
            return Ok(());
        };
        // Still owed, so no other side sent `_siriStop` or will send it.
        let stop = SiriStop { ptt_flags };
        let result = self.client.release_request(&stop).await.map(drop);
        // Not sent in time: the drop sends it without a timeout.
        self.stop_again = matches!(result, Err(Error::SendTimeout(_)));
        result
    }

    /// True if the start failed and `_siriStart` was not sent.
    fn start_not_sent(&self) -> bool {
        self.start_error.as_ref().is_some_and(Error::is_not_sent)
    }

    /// Reads the answer to `_siriStart` without a wait, if it was not read
    /// yet. Fails with a copy of the start error, if the start failed; the
    /// kept audio is then dropped. A connection that closed after the session
    /// ended is no start error.
    fn check_start(&mut self) -> Result<(), Error> {
        if let Some(pending) = &mut self.start
            && let Some(result) = self.client.check_reply(pending)
        {
            self.start = None;
            match result {
                Ok(()) => {}
                Err(Error::Closed | Error::Disconnected) if self.ended => {}
                Err(err) => {
                    tracing::debug!(parent: self.client.span(), elapsed = ?self.begin.elapsed(), "Siri start failed");
                    if err.is_not_sent() {
                        // No `_siriStop` for a start that was not sent, also
                        // not from the drop.
                        self.client.take_siri_stop();
                        self.stop_again = false;
                    }
                    self.start_error = Some(err);
                    self.clear_audio();
                }
            }
        }
        self.start_error
            .as_ref()
            .map_or(Ok(()), |err| Err(copy_start_error(err)))
    }

    /// Drops the audio that is not sent yet.
    fn clear_audio(&mut self) {
        self.data.clear();
        self.sizes.clear();
        self.levels.clear();
        self.sent_bytes = 0;
        self.sent_sizes = 0;
    }

    /// True after the session ended: the device stopped recording, or a
    /// [`HidCommand::Menu`](super::HidCommand::Menu) press over this
    /// connection ended it (see [`Client::button`]). Call
    /// [`finish`](Self::finish) then; audio given after this is not sent.
    /// An [`Event::SiriEndpoint`](super::Event::SiriEndpoint) before the
    /// first audio is sent is most likely the late one of an earlier session,
    /// so it does not count. A Menu press counts also before the first audio.
    ///
    /// With push-to-talk, tvOS 26 stops recording only after [`finish`](Self::finish).
    #[must_use]
    pub fn ended(&self) -> bool {
        self.ended
            || self.client.siri_stops() != self.stops
            || (self.packets > 0 && self.client.siri_endpoints() != self.endpoints)
    }

    /// Like [`ended`](Self::ended). Stores the end and logs it once. Before
    /// the first audio, takes a new endpoint as the start value. After an
    /// endpoint that ends the session, no `_siriStop` is owed.
    fn check_ended(&mut self) -> bool {
        if self.ended {
            return true;
        }
        if self.client.siri_stops() != self.stops {
            self.ended = true;
            tracing::debug!(parent: self.client.span(), elapsed = ?self.begin.elapsed(), packets = self.packets, "Siri ended by a Menu key");
            return true;
        }
        let endpoints = self.client.siri_endpoints();
        if endpoints != self.endpoints {
            if self.packets == 0 {
                self.endpoints = endpoints;
                tracing::debug!(parent: self.client.span(), elapsed = ?self.begin.elapsed(), "Siri endpoint before audio, ignored");
            } else {
                self.ended = true;
                // The device ended the session, so no `_siriStop` is sent.
                self.client.take_siri_stop();
                tracing::debug!(parent: self.client.span(), elapsed = ?self.begin.elapsed(), packets = self.packets, "Siri endpoint");
            }
        }
        self.ended
    }

    /// Sends full events, and with `all` also the last part.
    async fn send_events(&mut self, all: bool) -> Result<(), Error> {
        loop {
            let left = self.sizes.len() - self.sent_sizes;
            if left == 0 || self.check_ended() {
                self.clear_audio();
                return Ok(());
            }
            if left < PACKETS_PER_EVENT && !all {
                // Moves the few packets left to the front, so `data` does not grow.
                self.data.drain(..self.sent_bytes);
                self.sizes.drain(..self.sent_sizes);
                self.levels.drain(..self.sent_sizes);
                self.sent_bytes = 0;
                self.sent_sizes = 0;
                return Ok(());
            }
            let n = left.min(PACKETS_PER_EVENT);
            let now = Instant::now();
            // A late event does not make later events go faster. No timer
            // when the time has come: a timer waits until its next tick.
            let at = match self.next {
                Some(next) if next > now => {
                    tokio::time::sleep_until(next).await;
                    next
                }
                _ => now,
            };
            if self.check_ended() {
                continue;
            }
            let sizes = &self.sizes[self.sent_sizes..self.sent_sizes + n];
            let len: usize = sizes.iter().map(|&s| usize::from(s)).sum();
            // `n` is at most 5.
            #[allow(clippy::cast_possible_truncation)]
            let count = n as u32;
            let data = &self.data[self.sent_bytes..self.sent_bytes + len];
            let levels = &self.levels[self.sent_sizes..self.sent_sizes + n];
            let gain = event_level(levels, self.gain);
            let audio = SiriAudio { data, sizes, gain };
            self.client.send_event(&audio).await?;
            // Only after a send, so a failed send does not delay the next one.
            self.next = Some(at + PACKET * count);
            if self.packets == 0 {
                tracing::debug!(parent: self.client.span(), elapsed = ?self.begin.elapsed(), "Siri first audio");
            }
            // Sent packets are not sent again.
            self.sent_bytes += len;
            self.sent_sizes += n;
            self.packets += count;
        }
    }
}

/// Size of one packet, which must fit in a `u16`.
fn packet_size(packet: &[u8]) -> Result<u16, Error> {
    u16::try_from(packet.len()).map_err(|_| Error::InvalidArgument(Argument::PacketSize))
}

/// Adds a packet to the ones that are not sent yet. `squares` is the sum of
/// the squares of its PCM samples.
#[cfg(feature = "opus")]
fn keep(
    data: &mut Vec<u8>,
    sizes: &mut Vec<u16>,
    levels: &mut Vec<u64>,
    packet: &[u8],
    squares: u64,
) -> Result<(), Error> {
    let size = packet_size(packet)?;
    data.extend_from_slice(packet);
    sizes.push(size);
    levels.push(squares);
    Ok(())
}

/// Sum of the squares of `pcm`. Exact: one frame gives at most 320 * 2^30.
#[cfg(feature = "opus")]
fn sum_squares(pcm: &[i16]) -> u64 {
    pcm.iter()
        .map(|&s| u64::from(s.unsigned_abs()).pow(2))
        .sum()
}

/// Level of an audio event from the entries of its packets in `Siri::levels`.
/// With a packet from [`Siri::send`], it is `gain`. Else it is the root mean
/// square of the PCM samples, where 1.0 is full scale.
fn event_level(levels: &[u64], gain: f32) -> f32 {
    let mut squares = 0;
    for &level in levels {
        if level == USE_GAIN {
            return gain;
        }
        squares += level;
    }
    // Both are far below 2^53, so the casts are exact.
    #[allow(clippy::cast_precision_loss)]
    let mean = squares as f64 / (levels.len() * FRAME) as f64;
    (mean.sqrt() / 32_768.0).min(1.0) as f32
}

/// Copy of a start error. A start fails only with an error answer of the
/// device, [`Error::NoAnswer`], [`Error::SendTimeout`], [`Error::Closed`] or
/// [`Error::Disconnected`].
fn copy_start_error(err: &Error) -> Error {
    match err {
        Error::Companion(err) => Error::Companion(err.clone()),
        Error::NoAnswer(id) => Error::NoAnswer(id),
        Error::SendTimeout(id) => Error::SendTimeout(id),
        Error::Closed => Error::Closed,
        _ => Error::Disconnected,
    }
}

/// Shows counts and flags, not the audio.
impl std::fmt::Debug for Siri {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Siri")
            .field("packets", &self.packets)
            .field("kept", &(self.sizes.len() - self.sent_sizes))
            .field("held", &self.key.is_some())
            .field("ended", &self.ended())
            .field("ptt_flags", &self.ptt_flags)
            .finish_non_exhaustive()
    }
}

impl Drop for Siri {
    /// Queues the release: the Siri key up, if the key is held, and then
    /// `_siriStop`, if this side has to send it. The pending answer to
    /// `_siriStart` is not read.
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            tracing::debug!(parent: self.client.span(), "Siri released on drop");
            // Queues the key up, before `_siriStop`.
            drop(key);
        }
        let ended = self.check_ended();
        // Always taken, so no `_siriStop` is owed after this `Siri`. `None` after a start that
        // was not sent, after an endpoint ended the session, and after `finish` or a Menu key
        // sent it.
        let owed = self.client.take_siri_stop().is_some();
        // A stop that is still owed is always sent. One that was not sent in
        // time is queued again only if the session has not ended.
        if owed || (self.stop_again && !ended) {
            let stop = SiriStop {
                ptt_flags: self.ptt_flags,
            };
            let _ = self.client.queue_event(&stop, true);
        }
        self.client.siri_active().store(false, Ordering::Release);
    }
}
