//! Siri over Companion or MRP, from [`AppleTv::start_siri`](crate::AppleTv::start_siri).

use bytes::Bytes;

use crate::{Error, companion, mrp};

/// Siri listening to voice input, from [`AppleTv::start_siri`](crate::AppleTv::start_siri).
///
/// Siri is released when this is dropped, but call [`finish`](Self::finish)
/// to send the rest of the audio and to know whether the release failed.
/// Over Companion, the Siri key is held down while this exists, and the
/// release is the Siri key up and then `_siriStop`. After a Menu press ended
/// the session (see [`ended`](Self::ended)), only the key up is sent. A start
/// error over Companion shows in [`send`](Self::send), `push_pcm` or
/// [`finish`](Self::finish), see
/// [`companion::Client::start_siri`](crate::companion::Client::start_siri).
/// It holds a client clone, so dropping the other clones does not stop the connection.
#[must_use = "Siri stays active until `finish` is called or this is dropped"]
#[derive(Debug)]
#[non_exhaustive]
pub enum Siri {
    /// Over Companion, as the iPhone remote sends it.
    Companion(companion::Siri),
    /// Over MRP. tvOS 27.2 and 27.2.1 record but do not hear this audio;
    /// tvOS 26.6.1 and 27.3 hear it.
    Mrp(mrp::Siri),
}

/// Checks that code outside the crate cannot match [`Siri`] without a
/// wildcard arm.
///
/// ```compile_fail
/// fn name(siri: &ratv::Siri) -> &'static str {
///     match siri {
///         ratv::Siri::Companion(_) => "Companion",
///         ratv::Siri::Mrp(_) => "MRP",
///     }
/// }
/// ```
///
/// The same match with a wildcard arm compiles.
///
/// ```
/// fn name(siri: &ratv::Siri) -> &'static str {
///     match siri {
///         ratv::Siri::Companion(_) => "Companion",
///         ratv::Siri::Mrp(_) => "MRP",
///         _ => "other",
///     }
/// }
/// ```
#[cfg(doctest)]
struct SiriMatch;

/// Checks at compile time that [`Siri`] can move to another task.
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<Siri>();
};

impl Siri {
    /// Sends one Opus packet of 20 ms, 16 kHz, mono.
    /// Send one packet every 20 ms. A packet over 65535 bytes gives
    /// [`Error::InvalidArgument`]. On a closed connection, fails with
    /// [`Error::Closed`], unless a Menu press ended the Companion session
    /// before (see [`ended`](Self::ended)). Over MRP, fails with
    /// [`Error::SiriNotRecording`] after 30 s of audio kept while the device
    /// does not record.
    /// Over Companion, when the start failed (an error answer to
    /// `_siriStart`, [`Error::NoAnswer`] or [`Error::SendTimeout`] after its
    /// time limit, or a connection that closed), this call and each later
    /// one fails with that error and the audio is dropped; call
    /// [`finish`](Self::finish) then. The event of the packet carries the
    /// level of [`set_gain`](Self::set_gain), or 1.0.
    /// On [`Error::QueueFull`] the packet is kept and sent with the next
    /// call; do not send it again. Over Companion, it is also kept if the
    /// returned future is dropped.
    /// Over Companion, the packet is copied into the buffer of packets that
    /// are not sent yet, which allocates nothing once the buffer has grown.
    /// Over MRP, the packet is copied into a new `Bytes`; to keep a packet
    /// without a copy, use [`mrp::Siri::send`](crate::mrp::Siri::send).
    pub async fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
        match self {
            Self::Companion(s) => s.send(packet).await,
            Self::Mrp(s) => s.send(Bytes::copy_from_slice(packet)).await,
        }
    }

    /// Sends signed 16-bit, 16 kHz, mono PCM in chunks of any size.
    /// Do not mix with [`send`](Self::send). Fails with [`Error::Closed`],
    /// over Companion with the start error, and, over MRP,
    /// [`Error::SiriNotRecording`] as [`send`](Self::send)
    /// does; then the samples of a frame that is not full yet are dropped
    /// with the kept audio. Over Companion, each event carries the level of
    /// its samples: their root mean square, where 1.0 is full scale.
    /// On [`Error::QueueFull`] the audio is kept and sent with the next call;
    /// do not push it again. Over Companion, it is also kept if the returned
    /// future is dropped.
    #[cfg(feature = "opus")]
    pub async fn push_pcm(&mut self, pcm: &[i16]) -> Result<(), Error> {
        match self {
            Self::Companion(s) => s.push_pcm(pcm).await,
            Self::Mrp(s) => s.push_pcm(pcm).await,
        }
    }

    /// Sets the level of the Companion audio events that are sent after this
    /// call, for packets from [`send`](Self::send): 0.0 is silence, 1.0 is
    /// full scale. Other values are limited to this range, and NaN counts as
    /// 1.0. See [`companion::Siri::set_gain`](crate::companion::Siri::set_gain).
    /// Does nothing over MRP, which sends no level.
    pub const fn set_gain(&mut self, gain: f32) {
        match self {
            Self::Companion(s) => s.set_gain(gain),
            Self::Mrp(_) => {}
        }
    }

    /// True after a Menu key press or click over the same Companion
    /// connection ended the session. Call [`finish`](Self::finish) then. Always false for
    /// MRP. It stays false when the device stops listening: audio given
    /// after that is still sent, see
    /// [`companion::Siri::ended`](crate::companion::Siri::ended).
    #[must_use]
    pub fn ended(&self) -> bool {
        match self {
            Self::Companion(s) => s.ended(),
            Self::Mrp(_) => false,
        }
    }

    /// Sends the rest of the audio and releases Siri. The device then answers.
    /// Over Companion, audio goes out no faster than real time, so this waits
    /// until the kept audio is sent, usually less than 100 ms.
    ///
    /// Fails with [`Error::SiriNoAudio`] if no audio was sent, for example
    /// because none was given, and with [`Error::Closed`] on a closed
    /// connection. Over MRP, waits for the device to record first; fails with
    /// [`Error::SiriNotRecording`] if it does not start in time, or at once
    /// if a send already failed with it and no audio was kept or sent after
    /// that. Over
    /// Companion, the release is the Siri key up and then `_siriStop`, and
    /// this waits for the answer to each. After a Menu press ended the
    /// session (see [`ended`](Self::ended)), only the key up is sent and
    /// this does not fail with [`Error::Closed`] for it. When the start
    /// failed, the rest of the audio is not sent, Siri is released, and this
    /// fails with the start error, unless the release fails. See
    /// [`companion::Siri::finish`](crate::companion::Siri::finish).
    /// Fails with [`Error::QueueFull`] if the outbox is full: the rest of the
    /// audio is not sent, and Siri is released.
    ///
    /// Over Companion on tvOS 27.2.1, when the device stopped listening before
    /// this call, the dimmed Siri layer could stay on the screen after the
    /// answer, and no remote could navigate in the app for some minutes.
    /// Control Center still worked. Apple's Siri Remote does the same. To
    /// avoid it, call this before the device stops listening. The
    /// [`Event::SiriEndpoint`](crate::companion::Event::SiriEndpoint) of
    /// [`companion::Client::events`](crate::companion::Client::events) tells
    /// when it stopped, see
    /// [`companion::Siri::ended`](crate::companion::Siri::ended). Pressing
    /// Siri and then Back twice removed the Siri layer.
    ///
    /// Over Companion, keep the connection open until the device has answered,
    /// for example for 20 s: the answer can take some seconds. On tvOS 27.2.1,
    /// when the connection closed a few seconds after `finish`, Siri did not
    /// answer. Over MRP this was not tested.
    pub async fn finish(self) -> Result<(), Error> {
        match self {
            Self::Companion(s) => s.finish().await,
            Self::Mrp(s) => s.finish().await,
        }
    }
}
