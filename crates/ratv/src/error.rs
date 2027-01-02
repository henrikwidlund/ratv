/// The argument that [`Error::InvalidArgument`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Argument {
    /// A volume level.
    Volume,
    /// A position in the current item.
    Position,
    /// A number of seconds to skip.
    Seconds,
    /// A playback rate.
    Rate,
    /// A rating.
    Rating,
    /// The size of a Siri audio packet.
    PacketSize,
    /// `ClientOptions::timeout` or `PairOptions::timeout` is zero.
    Timeout,
    /// `ClientOptions::connect_timeout` is zero.
    ConnectTimeout,
    /// `ClientOptions::stall_timeout` is zero.
    StallTimeout,
    /// `ClientOptions::write_timeout` is zero.
    WriteTimeout,
    /// `PairOptions::name` has a control character.
    Name,
    /// Text that is not a MAC address, see `MacAddress`.
    MacAddress,
    /// A pairing PIN that is empty or has a character that is not a digit
    /// from 0 to 9.
    Pin,
    /// A pairing password or an AirPlay password of the connect options
    /// that is empty.
    Password,
    /// The size of an MRP message: more than 4 MiB after encoding.
    MessageSize,
    /// A song list that is empty or has too many songs.
    Songs,
    /// A start index that is not in the song list.
    StartIndex,
}

impl Argument {
    /// The name in words, for example `packet size`. Lowercase, except for
    /// `MAC` and `PIN`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Volume => "volume",
            Self::Position => "position",
            Self::Seconds => "seconds",
            Self::Rate => "rate",
            Self::Rating => "rating",
            Self::PacketSize => "packet size",
            Self::Timeout => "timeout",
            Self::ConnectTimeout => "connect timeout",
            Self::StallTimeout => "stall timeout",
            Self::WriteTimeout => "write timeout",
            Self::Name => "name",
            Self::MacAddress => "MAC address",
            Self::Pin => "PIN",
            Self::Password => "password",
            Self::MessageSize => "message size",
            Self::Songs => "songs",
            Self::StartIndex => "start index",
        }
    }
}

impl std::fmt::Display for Argument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Error from a device connection.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Network error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// Pairing or encryption error.
    #[error(transparent)]
    Hap(#[from] ratv_hap::Error),
    /// Companion protocol error.
    #[cfg(feature = "companion")]
    #[error(transparent)]
    Companion(#[from] ratv_companion::Error),
    /// AirPlay transport error.
    #[cfg(feature = "mrp")]
    #[error(transparent)]
    Airplay(#[from] ratv_airplay::Error),
    /// MRP error.
    #[cfg(feature = "mrp")]
    #[error(transparent)]
    Mrp(#[from] ratv_mrp::Error),
    /// The device did not run an MRP command.
    #[cfg(feature = "mrp")]
    #[error("command failed: send error {send_error}, handler status {handler_status}")]
    CommandFailed {
        /// `SendError` value.
        send_error: i32,
        /// `HandlerReturnStatus` value.
        handler_status: i32,
    },
    /// The protocol needed for this call is not connected.
    #[cfg(all(feature = "companion", feature = "mrp"))]
    #[error("{0} is not connected")]
    NotConnected(crate::Protocol),
    /// No address to connect to was given.
    #[error("no endpoints")]
    NoEndpoints,
    /// A value is outside its range, for example a volume of NaN, an option
    /// of a connect or pairing call is not valid, a PIN is not only digits,
    /// a pairing password is empty, text is not a MAC address, an MRP
    /// message is over 4 MiB after encoding, a song list is empty or too
    /// long, or a start index is not in the song list.
    #[error("invalid {0}")]
    InvalidArgument(Argument),
    /// The app's command list does not have this command. For
    /// [`Command::ChangePlaybackRate`](ratv_mrp::proto::Command::ChangePlaybackRate),
    /// also when the app does not list the rate or sent no command list.
    /// Nothing was sent.
    #[cfg(feature = "mrp")]
    #[error("the app does not list {0:?}")]
    NotListed(ratv_mrp::proto::Command),
    /// No text field has focus on the device.
    #[error("no text field has focus")]
    NoTextField,
    /// The device did not say whether captions are on. Nothing was sent.
    #[error("the caption state is not known")]
    CaptionsUnknown,
    /// Another Siri session is active.
    #[error("Siri is already active")]
    SiriActive,
    /// Siri is off in the device settings.
    #[error("Siri is off on the device")]
    SiriDisabled,
    /// The device did not start recording voice input.
    /// Siri may be off in the device settings.
    #[error("Siri did not start recording")]
    SiriNotRecording,
    /// Siri was released without audio.
    #[error("no audio was sent to Siri")]
    SiriNoAudio,
    /// Siri was not started because the device is asleep. Over Companion,
    /// the Siri key was pressed and released, as the iPhone remote does, and
    /// no Siri session was started. Wake the device first.
    #[error("Siri was not started, the device is asleep")]
    SiriAsleep,
    /// The device cannot change the volume, for example with HDMI audio without CEC.
    #[error("volume control is not available")]
    VolumeNotAvailable,
    /// The item has no next or previous chapter.
    #[error("no such chapter")]
    NoChapter,
    /// Connecting, a handshake step or a write did not finish in time.
    #[error("timed out")]
    Timeout,
    /// The device did not answer this request in time. Also the reason from
    /// `closed` when the device stopped answering: Companion requests or MRP
    /// feedback.
    #[error("no answer to {0}")]
    NoAnswer(&'static str),
    /// The request was not written to the network in time, for example
    /// because the device does not read. It was removed, so it is not sent.
    /// The Companion release of `hold`, `ButtonHold`, `KeyHold` and
    /// `Siri::finish` is queued again, see [`Error::is_not_sent`]. After a Menu
    /// key ended the Siri session, that is only the Siri key up, not `_siriStop`.
    /// Over Companion, `Siri::send`, `push_pcm` and `finish` also return it
    /// when `_siriStart` was not sent in time; then no `_siriStop` is sent,
    /// unless a Menu key was pressed before the error was returned.
    #[error("{0} was not sent in time")]
    SendTimeout(&'static str),
    /// The connection closed while a call or a connect step waited. The request
    /// may have been sent. Also the reason from `closed` when the device closed
    /// the connection.
    #[error("connection closed")]
    Disconnected,
    /// The connection was closed before this message was queued or before it
    /// was taken from the outbox, so it was not sent. Earlier messages of the
    /// same call may have been sent.
    #[error("connection is closed, not sent")]
    Closed,
    /// Too much data waits to be sent. The device does not read it.
    /// This message was not sent. Earlier messages of the same call may have
    /// been sent.
    #[error("send queue is full")]
    QueueFull,
    /// Device sent something unexpected.
    #[error("protocol error: {0}")]
    Protocol(&'static str),
    /// The background task of the connection panicked, so the connection
    /// closed. The reason from `closed`. This is a bug in the library.
    #[error("background task panicked")]
    TaskPanicked,
    /// A Companion pairing step failed while waiting for the reply.
    /// Network errors are [`Error::Io`] instead.
    #[cfg(feature = "companion")]
    #[error("{step}: {source}{}", Skipped(.skipped))]
    PairingStep {
        /// The reply we waited for, for example `pair-setup M2`.
        step: &'static str,
        /// Type and payload length of the first frames skipped while waiting,
        /// at most 8.
        skipped: Vec<(u8, usize)>,
        /// The cause. [`Error::root_cause`] gives the cause of nested steps.
        source: Box<Self>,
    },
}

/// Shows skipped frames, or nothing if there are none.
#[cfg(feature = "companion")]
struct Skipped<'a>(&'a [(u8, usize)]);

#[cfg(feature = "companion")]
impl core::fmt::Display for Skipped<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (i, (ty, len)) in self.0.iter().enumerate() {
            let sep = if i == 0 { " (skipped frames: " } else { "; " };
            write!(f, "{sep}type {ty}, {len} bytes")?;
        }
        if self.0.is_empty() {
            Ok(())
        } else {
            f.write_str(")")
        }
    }
}

/// Companion error code of a device that allows access only to people who
/// share its home (-6776 as an unsigned 16-bit value). The message is
/// `Non-home access not allowed`.
#[cfg(feature = "companion")]
const NON_HOME_ACCESS: i64 = 58_760;

// `EHOSTDOWN` of the target (`WSAEHOSTDOWN` on Windows): the host is down,
// for example asleep. std has no `ErrorKind` for it.
#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    any(
        target_arch = "mips",
        target_arch = "mips32r6",
        target_arch = "mips64",
        target_arch = "mips64r6"
    )
))]
const EHOSTDOWN: Option<i32> = Some(147);
#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    any(target_arch = "sparc", target_arch = "sparc64")
))]
const EHOSTDOWN: Option<i32> = Some(64);
#[cfg(any(
    all(
        any(target_os = "linux", target_os = "android"),
        not(any(
            target_arch = "mips",
            target_arch = "mips32r6",
            target_arch = "mips64",
            target_arch = "mips64r6",
            target_arch = "sparc",
            target_arch = "sparc64"
        ))
    ),
    target_os = "fuchsia"
))]
const EHOSTDOWN: Option<i32> = Some(112);
#[cfg(any(
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
const EHOSTDOWN: Option<i32> = Some(64);
#[cfg(any(target_os = "illumos", target_os = "solaris"))]
const EHOSTDOWN: Option<i32> = Some(147);
#[cfg(windows)]
const EHOSTDOWN: Option<i32> = Some(10064);
#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "fuchsia",
    target_vendor = "apple",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "illumos",
    target_os = "solaris",
    windows
)))]
const EHOSTDOWN: Option<i32> = None;

/// True if the network, the route or the host is down. See
/// [`Error::is_network_down`].
fn io_network_down(e: &std::io::Error) -> bool {
    use std::io::ErrorKind;

    matches!(
        e.kind(),
        ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable | ErrorKind::NetworkDown
    ) || (EHOSTDOWN.is_some() && e.raw_os_error() == EHOSTDOWN)
}

impl From<tokio::time::error::Elapsed> for Error {
    fn from(_: tokio::time::error::Elapsed) -> Self {
        Self::Timeout
    }
}

impl Error {
    /// The cause of a failed pairing step, also of nested steps. Other
    /// errors give `self`. `is_closed`, `is_refused`, `is_network_down`,
    /// `is_timeout`, `is_not_reading`, `is_transient`, `is_auth` and
    /// `is_other_device` use it,
    /// so a pairing step gives the answer of its cause. It does not follow
    /// `source()` of other errors.
    #[must_use]
    pub const fn root_cause(&self) -> &Self {
        match self {
            #[cfg(feature = "companion")]
            Self::PairingStep { source, .. } => source.root_cause(),
            _ => self,
        }
    }

    /// True if a connect step got no answer in time.
    #[cfg(any(feature = "companion", feature = "mrp"))]
    pub(crate) const fn is_stall(&self) -> bool {
        matches!(self.root_cause(), Self::Timeout)
    }

    /// True if the connection is closed; connect again. True for
    /// [`Error::Closed`] and [`Error::Disconnected`], also as the cause of a
    /// failed pairing step.
    #[doc = ""]
    #[cfg_attr(
        all(feature = "companion", feature = "mrp"),
        doc = "With [`AppleTv`](crate::AppleTv), use",
        doc = "[`connect_missing`](crate::AppleTv::connect_missing). It also adds a",
        doc = "protocol that did not connect ([`Error::NotConnected`]).",
        doc = ""
    )]
    /// For the error of a call, not for the error from `closed`.
    #[must_use]
    pub const fn is_closed(&self) -> bool {
        matches!(self.root_cause(), Self::Closed | Self::Disconnected)
    }

    /// True if the device refused the TCP connection. The service may listen
    /// on another port now, so scan again to find it. Other connect errors,
    /// for example [`Error::Timeout`], can mean that the device is still starting.
    /// Also true as the cause of a failed pairing step.
    #[must_use]
    pub fn is_refused(&self) -> bool {
        use std::io::ErrorKind;

        matches!(self.root_cause(), Self::Io(e) if e.kind() == ErrorKind::ConnectionRefused)
    }

    /// True if something did not finish in time: [`Error::Timeout`],
    /// [`Error::NoAnswer`], [`Error::SendTimeout`], a network timeout
    /// ([`std::io::ErrorKind::TimedOut`]), and a pairing step that timed out.
    /// The device may be busy, asleep or gone. [`Error::QueueFull`] also means
    /// that the device does not read, but is not included.
    #[must_use]
    pub fn is_timeout(&self) -> bool {
        match self.root_cause() {
            Self::Timeout | Self::NoAnswer(_) | Self::SendTimeout(_) => true,
            Self::Io(e) => e.kind() == std::io::ErrorKind::TimedOut,
            _ => false,
        }
    }

    /// True if the device does not read what is sent: [`Error::SendTimeout`]
    /// or [`Error::QueueFull`], also as the cause of a failed pairing step.
    /// The connection can still be open. A write that hits
    /// `ClientOptions::write_timeout` closes the connection with
    /// [`Error::Timeout`], which is not included.
    #[must_use]
    pub const fn is_not_reading(&self) -> bool {
        matches!(self.root_cause(), Self::SendTimeout(_) | Self::QueueFull)
    }

    /// True if the network or the route to the device is down
    /// ([`std::io::ErrorKind::NetworkUnreachable`],
    /// [`std::io::ErrorKind::HostUnreachable`] or
    /// [`std::io::ErrorKind::NetworkDown`]), or if the system says that the
    /// device is down (`EHOSTDOWN`, `WSAEHOSTDOWN` on Windows). Also true as
    /// the cause of a failed pairing step. This is common right after the host
    /// starts or changes its network setup, and on macOS when the device sleeps.
    /// Connect again later.
    #[must_use]
    pub fn is_network_down(&self) -> bool {
        matches!(self.root_cause(), Self::Io(e) if io_network_down(e))
    }

    /// True if the same call can work when it is tried again later. The
    /// device, the network or another active call stopped it at that time;
    /// the call itself is valid. True if [`is_closed`](Self::is_closed),
    /// [`is_timeout`](Self::is_timeout),
    /// [`is_network_down`](Self::is_network_down) or
    /// [`is_refused`](Self::is_refused) is true. Also true for:
    ///
    /// - [`Error::QueueFull`] and [`Error::SiriActive`].
    /// - A network error that closed the connection or that comes from a network change:
    ///   [`std::io::ErrorKind::ConnectionReset`], [`std::io::ErrorKind::ConnectionAborted`],
    ///   [`std::io::ErrorKind::BrokenPipe`], [`std::io::ErrorKind::UnexpectedEof`],
    ///   [`std::io::ErrorKind::NotConnected`] and [`std::io::ErrorKind::AddrNotAvailable`].
    /// - A pairing error where the device is busy, pairing is not available now, or the device asks
    ///   to try again after some seconds ([`ratv_hap::DeviceError::Busy`],
    ///   [`ratv_hap::DeviceError::Unavailable`], [`ratv_hap::DeviceError::Backoff`]).
    /// - A pairing step whose cause is transient.
    #[cfg_attr(
        all(feature = "companion", feature = "mrp"),
        doc = "- [`Error::NotConnected`]; call",
        doc = "  [`connect_missing`](crate::AppleTv::connect_missing) before the next try."
    )]
    ///
    /// After a closed connection, connect again before the next try. After
    /// a refused connect, scan again first: the service may use another port.
    ///
    /// False for all other errors. Trying the same call again does not help
    /// until something changes, for example after [`Error::InvalidArgument`],
    /// an error answer to a request (see [`is_rejected`](Self::is_rejected)),
    /// an AirPlay password that is missing or wrong, or rejected credentials.
    /// Also false for a locked check of the AirPlay password
    /// (`is_password_locked`): how long the lock lasts is not known, so do
    /// not try again in a loop.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        use ratv_hap::DeviceError;
        use std::io::ErrorKind;

        if matches!(
            self.hap(),
            Some(ratv_hap::Error::Device(
                DeviceError::Busy | DeviceError::Unavailable | DeviceError::Backoff(_)
            ))
        ) {
            return true;
        }
        // Each variant is listed, so a new variant needs a choice here.
        match self.root_cause() {
            Self::Io(e) => {
                io_network_down(e)
                    || matches!(
                        e.kind(),
                        ErrorKind::TimedOut
                            | ErrorKind::ConnectionRefused
                            | ErrorKind::ConnectionReset
                            | ErrorKind::ConnectionAborted
                            | ErrorKind::BrokenPipe
                            | ErrorKind::UnexpectedEof
                            | ErrorKind::NotConnected
                            | ErrorKind::AddrNotAvailable
                    )
            }
            // `root_cause` does not return a pairing step.
            #[cfg(feature = "companion")]
            Self::PairingStep { .. } => false,
            #[cfg(all(feature = "companion", feature = "mrp"))]
            Self::NotConnected(_) => true,
            Self::Timeout
            | Self::NoAnswer(_)
            | Self::SendTimeout(_)
            | Self::Disconnected
            | Self::Closed
            | Self::QueueFull
            | Self::SiriActive => true,
            // Pairing errors inside these are handled above.
            Self::Hap(_) => false,
            #[cfg(feature = "companion")]
            Self::Companion(_) => false,
            #[cfg(feature = "mrp")]
            Self::Airplay(_) | Self::Mrp(_) | Self::CommandFailed { .. } | Self::NotListed(_) => {
                false
            }
            Self::NoEndpoints
            | Self::InvalidArgument(_)
            | Self::NoTextField
            | Self::CaptionsUnknown
            | Self::SiriDisabled
            | Self::SiriNotRecording
            | Self::SiriNoAudio
            | Self::SiriAsleep
            | Self::VolumeNotAvailable
            | Self::NoChapter
            | Self::Protocol(_)
            | Self::TaskPanicked => false,
        }
    }

    /// True if the device got a request and answered with an error, for
    /// example because the app has no handler for a command. Companion connect
    /// also returns it if the device rejects the system info or session start
    /// request, and MRP connect and pairing if the device answers an RTSP
    /// request with an error status. Also true when the MRP connect fails
    /// because the device asks for the AirPlay password, did not accept it
    /// or has locked its check. Also true when the device allows access
    /// only to people who share its home and answers over AirPlay, see
    /// [`is_access_denied`](Self::is_access_denied). Other pairing errors are
    /// not included.
    #[must_use]
    pub const fn is_rejected(&self) -> bool {
        match self {
            #[cfg(feature = "companion")]
            Self::Companion(ratv_companion::Error::Device { .. }) => true,
            #[cfg(feature = "mrp")]
            Self::Mrp(ratv_mrp::Error::Device { .. })
            | Self::CommandFailed { .. }
            | Self::Airplay(
                ratv_airplay::Error::Status(_)
                | ratv_airplay::Error::PasswordRequired
                | ratv_airplay::Error::PasswordRejected
                | ratv_airplay::Error::PasswordLocked
                | ratv_airplay::Error::AccessDenied,
            ) => true,
            _ => false,
        }
    }

    /// True if the MRP connect failed because the device asks for the
    /// AirPlay password and none is set. Set
    /// [`ClientOptions::airplay_password`](crate::ClientOptions::airplay_password)
    /// and connect again.
    #[cfg(feature = "mrp")]
    #[must_use]
    pub const fn is_password_required(&self) -> bool {
        matches!(self, Self::Airplay(ratv_airplay::Error::PasswordRequired))
    }

    /// True if the MRP connect failed because the device did not accept the
    /// AirPlay password. Correct
    /// [`ClientOptions::airplay_password`](crate::ClientOptions::airplay_password)
    /// and connect again. After several wrong passwords in a row the device
    /// locks the check, see [`is_password_locked`](Self::is_password_locked).
    #[cfg(feature = "mrp")]
    #[must_use]
    pub const fn is_password_rejected(&self) -> bool {
        matches!(self, Self::Airplay(ratv_airplay::Error::PasswordRejected))
    }

    /// True if the MRP connect failed because the device has locked the
    /// check of the AirPlay password: it answered a request that carried the
    /// password with status 453. An Apple TV did this after 7 connects in a
    /// row with a wrong password. How long the lock lasts is not known, so
    /// do not connect again at once. In one test the lock was gone about
    /// 12 minutes later, after the password setting was turned off and on.
    #[cfg(feature = "mrp")]
    #[must_use]
    pub const fn is_password_locked(&self) -> bool {
        matches!(self, Self::Airplay(ratv_airplay::Error::PasswordLocked))
    }

    /// True if the device refused a pairing start or an MRP connect because
    /// "Allow Access" in its AirPlay settings is "Only People Sharing This
    /// Home". Pairing again does not help: the user must change the setting.
    /// `Device::pairing_disabled` of a scan tells the setting before a call.
    ///
    /// Seen on an Apple TV 4K (AppleTV18,1, tvOS 27.3.1): the MRP connect and
    /// the start of an AirPlay pairing fail with `AccessDenied`, and the start
    /// of a Companion pairing fails with the device error 58760. A Companion
    /// connect with stored credentials works. The device shows no message.
    ///
    /// [`is_rejected`](Self::is_rejected) is true only for the answer over
    /// AirPlay, not for the Companion pairing error.
    #[must_use]
    pub const fn is_access_denied(&self) -> bool {
        match self {
            #[cfg(feature = "mrp")]
            Self::Airplay(ratv_airplay::Error::AccessDenied) => true,
            #[cfg(feature = "companion")]
            Self::PairingStep { source, .. } => matches!(
                source.root_cause(),
                Self::Companion(ratv_companion::Error::Device {
                    code: NON_HOME_ACCESS,
                    ..
                })
            ),
            _ => false,
        }
    }

    /// The code of an MRP device error, see
    /// [`ErrorCodes`](crate::mrp::ErrorCodes). `None` for every other error.
    /// Compare it with a code as `i32`, for example
    /// `ErrorCodes::CouldNotFindNowPlayingClient as i32`.
    /// The code can be a value that `ErrorCodes` does not have, for example
    /// after a failed voice input registration.
    #[cfg(feature = "mrp")]
    #[must_use]
    pub const fn mrp_device_code(&self) -> Option<i32> {
        match self {
            Self::Mrp(ratv_mrp::Error::Device { code, .. }) => Some(*code),
            _ => None,
        }
    }

    /// True if a message was too large. Over MRP: our message was over 4 MiB
    /// after encoding ([`Argument::MessageSize`]); nothing was sent and the
    /// connection stays open. Over Companion, from a call on an open
    /// connection: our message, for example a very long text or URL. Nothing was
    /// sent and the connection stays open. From `closed`: a frame from the device.
    /// From Companion pairing: a name, model or client id that is too long; the
    /// pairing ends. From Companion connect, after pair-verify: a frame from the
    /// device.
    #[must_use]
    pub const fn is_too_large(&self) -> bool {
        match self {
            Self::InvalidArgument(Argument::MessageSize) => true,
            #[cfg(feature = "companion")]
            Self::Companion(ratv_companion::Error::FrameTooLarge(_)) => true,
            _ => false,
        }
    }

    /// True if the device rejected the credentials, or the PIN or the AirPlay
    /// password while pairing. Also true as the cause of a failed pairing
    /// step. After a failed connect, pair again to fix it.
    ///
    /// A device with another identifier is [`is_other_device`](Self::is_other_device) instead.
    /// False for an AirPlay password that is missing or wrong at the MRP
    /// connect: pairing again does not help there. False too for a device
    /// that allows access only to people who share its home, see
    /// [`is_access_denied`](Self::is_access_denied).
    #[must_use]
    pub const fn is_auth(&self) -> bool {
        matches!(
            self.hap(),
            Some(
                ratv_hap::Error::BadSignature
                    | ratv_hap::Error::BadProof
                    | ratv_hap::Error::Device(ratv_hap::DeviceError::Authentication)
            )
        )
    }

    /// True if pair-verify found a device with another identifier than the
    /// credentials. Usually another device now has the address, for example
    /// after the router gave the address to a new device. Scan again to find
    /// the paired device. Pairing again with this address pairs the other device.
    ///
    /// The identifier is checked before the signature, so a wrong device always
    /// gives this error, not [`is_auth`](Self::is_auth). Also true as the
    /// cause of a failed pairing step.
    #[must_use]
    pub const fn is_other_device(&self) -> bool {
        matches!(self.hap(), Some(ratv_hap::Error::UnknownAccessory))
    }

    /// The pairing error inside `self`, also inside `PairingStep`, if any.
    const fn hap(&self) -> Option<&ratv_hap::Error> {
        match self.root_cause() {
            Self::Hap(e) => Some(e),
            #[cfg(feature = "companion")]
            Self::Companion(ratv_companion::Error::Hap(e)) => Some(e),
            #[cfg(feature = "mrp")]
            Self::Airplay(ratv_airplay::Error::Hap(e)) => Some(e),
            _ => None,
        }
    }

    /// True if the request was not sent, so it is safe to send it again,
    /// for example after a reconnect. True for [`Error::Closed`],
    /// [`Error::SendTimeout`], [`Error::QueueFull`],
    /// [`Error::NoEndpoints`], [`Error::InvalidArgument`],
    /// [`Error::VolumeNotAvailable`], [`Error::NoChapter`],
    /// [`Error::NoTextField`], [`Error::CaptionsUnknown`],
    /// [`Error::SiriActive`], [`Error::SiriDisabled`],
    #[cfg_attr(feature = "mrp", doc = "[`Error::NotListed`],")]
    #[cfg_attr(
        all(feature = "companion", feature = "mrp"),
        doc = "[`Error::NotConnected`],"
    )]
    /// and for a Companion message that is too large (see
    /// [`is_too_large`](Self::is_too_large)).
    ///
    /// False does not mean that the device got the request. For example
    /// [`Error::Disconnected`] and [`Error::NoAnswer`] can come before or after
    /// the device got it.
    ///
    /// A call that sends more than one message can fail after it sent some of
    /// them. Then only the failing message was not sent. Examples: `hold`
    /// (`press` queues both events or neither), play and pause when they
    /// try another command or protocol after the first one failed, a
    /// Companion text call that sent `_tiStart` to start the text session
    /// and then fails with [`Error::NoTextField`]: it sent no `_tiC` event, and
    /// `launch_app` when it sent `LaunchApp` and then fails at `_launchApp`.
    ///
    /// If the press of `press`, `hold`, `button_down`, `key_down` or Siri
    /// was not sent, the release is not sent either. `tap` is a key press
    /// of Select, so this holds for it too. For touch, the release is the
    /// finger lift of Companion `swipe` and of each stroke of
    /// `swipe_direction`: it is not sent when the press of that swipe or
    /// stroke was not sent. The Companion release of `hold`, `ButtonHold`,
    /// `KeyHold` and `Siri::finish` that fails with [`Error::SendTimeout`] is
    /// still sent later, without a time limit, unless the connection closes
    /// first. So the device does not keep the button or Siri held. The
    /// Companion Siri release is the Siri key up and then `_siriStop`. After
    /// a Menu key ended the Siri session, only the key up is sent later, not
    /// `_siriStop`: the session is over on the device.
    ///
    /// Companion `start_siri` sends the Siri key and then `_siriStart`. When
    /// the Siri key press was not sent, no key release is sent. When
    /// `_siriStart` was not sent, no `_siriStop` is sent, but the key release
    /// is. The exception is a Menu press before the start error was
    /// returned: its `_siriStop` is still sent. [`Error::SiriAsleep`] gives
    /// false: the Siri key was sent.
    ///
    /// `double_tap` is not covered: when it fails, some of its 4 messages can
    /// still be sent.
    ///
    /// Not for the error from `closed`. Of the connect errors, rely on it only
    /// for [`Error::NoEndpoints`] and [`Error::InvalidArgument`]. Other connect
    /// errors can also give true, for example [`Error::Closed`].
    #[must_use]
    pub const fn is_not_sent(&self) -> bool {
        match self {
            Self::Closed
            | Self::SendTimeout(_)
            | Self::QueueFull
            | Self::NoEndpoints
            | Self::InvalidArgument(_)
            | Self::VolumeNotAvailable
            | Self::NoChapter
            | Self::NoTextField
            | Self::CaptionsUnknown
            | Self::SiriActive
            | Self::SiriDisabled => true,
            #[cfg(feature = "mrp")]
            Self::NotListed(_) => true,
            #[cfg(all(feature = "companion", feature = "mrp"))]
            Self::NotConnected(_) => true,
            #[cfg(feature = "companion")]
            Self::Companion(ratv_companion::Error::FrameTooLarge(_)) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_auth() {
        assert!(!Error::Hap(ratv_hap::Error::UnknownAccessory).is_auth());
        assert!(Error::Hap(ratv_hap::Error::BadSignature).is_auth());
        assert!(
            Error::Hap(ratv_hap::Error::Device(
                ratv_hap::DeviceError::Authentication
            ))
            .is_auth()
        );
        assert!(!Error::Hap(ratv_hap::Error::Decrypt).is_auth());
        assert!(!Error::Timeout.is_auth());
        #[cfg(feature = "mrp")]
        assert!(Error::Airplay(ratv_airplay::Error::Hap(ratv_hap::Error::BadProof)).is_auth());
        #[cfg(feature = "companion")]
        {
            let step = |source| Error::PairingStep {
                step: "pair-verify M4",
                skipped: Vec::new(),
                source: Box::new(source),
            };
            assert!(step(Error::Hap(ratv_hap::Error::BadSignature)).is_auth());
            assert!(!step(Error::Timeout).is_auth());
        }
    }

    #[test]
    fn is_other_device() {
        let unknown = || ratv_hap::Error::UnknownAccessory;
        assert!(Error::Hap(unknown()).is_other_device());
        assert!(!Error::Hap(ratv_hap::Error::BadSignature).is_other_device());
        assert!(!Error::Timeout.is_other_device());
        #[cfg(feature = "companion")]
        {
            assert!(Error::Companion(ratv_companion::Error::Hap(unknown())).is_other_device());
            let step = Error::PairingStep {
                step: "pair-verify M2",
                skipped: Vec::new(),
                source: Box::new(Error::Hap(unknown())),
            };
            assert!(step.is_other_device());
            assert!(!step.is_auth());
        }
        #[cfg(feature = "mrp")]
        assert!(Error::Airplay(ratv_airplay::Error::Hap(unknown())).is_other_device());
    }

    #[test]
    fn is_not_sent() {
        for err in [
            Error::Closed,
            Error::SendTimeout("x"),
            Error::QueueFull,
            Error::NoEndpoints,
            Error::InvalidArgument(Argument::Volume),
            Error::VolumeNotAvailable,
            Error::NoChapter,
            Error::NoTextField,
            Error::CaptionsUnknown,
            Error::SiriActive,
            Error::SiriDisabled,
        ] {
            assert!(err.is_not_sent(), "{err}");
        }
        for err in [
            Error::Disconnected,
            Error::NoAnswer("x"),
            Error::Timeout,
            Error::Protocol("x"),
            Error::TaskPanicked,
            Error::SiriAsleep,
        ] {
            assert!(!err.is_not_sent(), "{err}");
        }
        #[cfg(feature = "companion")]
        assert!(Error::Companion(ratv_companion::Error::FrameTooLarge(1)).is_not_sent());
        #[cfg(feature = "mrp")]
        assert!(Error::NotListed(ratv_mrp::proto::Command::ChangeShuffleMode).is_not_sent());
        #[cfg(all(feature = "companion", feature = "mrp"))]
        assert!(Error::NotConnected(crate::Protocol::Mrp).is_not_sent());
    }

    #[test]
    fn display() {
        let texts = [
            (Argument::Volume, "invalid volume"),
            (Argument::Position, "invalid position"),
            (Argument::Seconds, "invalid seconds"),
            (Argument::Rate, "invalid rate"),
            (Argument::Rating, "invalid rating"),
            (Argument::PacketSize, "invalid packet size"),
            (Argument::Timeout, "invalid timeout"),
            (Argument::ConnectTimeout, "invalid connect timeout"),
            (Argument::StallTimeout, "invalid stall timeout"),
            (Argument::WriteTimeout, "invalid write timeout"),
            (Argument::Name, "invalid name"),
            (Argument::MacAddress, "invalid MAC address"),
            (Argument::Pin, "invalid PIN"),
            (Argument::Password, "invalid password"),
            (Argument::MessageSize, "invalid message size"),
            (Argument::Songs, "invalid songs"),
            (Argument::StartIndex, "invalid start index"),
        ];
        for (argument, text) in texts {
            assert_eq!(Error::InvalidArgument(argument).to_string(), text);
        }
        assert_eq!(
            Error::SiriAsleep.to_string(),
            "Siri was not started, the device is asleep"
        );
        #[cfg(all(feature = "companion", feature = "mrp"))]
        {
            use crate::Protocol;
            let err = Error::NotConnected(Protocol::Companion);
            assert_eq!(err.to_string(), "Companion is not connected");
            let err = Error::NotConnected(Protocol::Mrp);
            assert_eq!(err.to_string(), "MRP is not connected");
        }
    }

    #[test]
    fn is_rejected() {
        assert!(!Error::Disconnected.is_rejected());
        assert!(!Error::NoAnswer("x").is_rejected());
        #[cfg(feature = "companion")]
        {
            let device = ratv_companion::Error::Device {
                code: 1,
                domain: String::new(),
                message: String::new(),
            };
            assert!(Error::Companion(device).is_rejected());
            assert!(!Error::Companion(ratv_companion::Error::FrameTooLarge(1)).is_rejected());
        }
        #[cfg(feature = "mrp")]
        {
            let device = ratv_mrp::Error::Device {
                code: 1,
                description: String::new(),
            };
            assert!(Error::Mrp(device).is_rejected());
            let failed = Error::CommandFailed {
                send_error: 0,
                handler_status: 404,
            };
            assert!(failed.is_rejected());
            assert!(Error::Airplay(ratv_airplay::Error::Status(403)).is_rejected());
            assert!(Error::Airplay(ratv_airplay::Error::PasswordRequired).is_rejected());
            assert!(Error::Airplay(ratv_airplay::Error::PasswordRejected).is_rejected());
            assert!(Error::Airplay(ratv_airplay::Error::PasswordLocked).is_rejected());
            assert!(!Error::Airplay(ratv_airplay::Error::HeadTooLarge).is_rejected());
        }
    }

    #[cfg(feature = "mrp")]
    #[test]
    fn airplay_password_errors() {
        let required = Error::Airplay(ratv_airplay::Error::PasswordRequired);
        let rejected = Error::Airplay(ratv_airplay::Error::PasswordRejected);
        let locked = Error::Airplay(ratv_airplay::Error::PasswordLocked);
        assert!(required.is_password_required());
        assert!(!required.is_password_rejected());
        assert!(rejected.is_password_rejected());
        assert!(!rejected.is_password_required());
        assert!(locked.is_password_locked());
        assert!(!locked.is_password_required());
        assert!(!locked.is_password_rejected());
        assert!(!required.is_password_locked());
        assert!(!rejected.is_password_locked());
        for err in [&required, &rejected, &locked] {
            assert!(!err.is_auth(), "{err}");
            assert!(!err.is_transient(), "{err}");
            assert!(!err.is_not_sent(), "{err}");
        }
        for err in [
            Error::Airplay(ratv_airplay::Error::Status(401)),
            Error::Airplay(ratv_airplay::Error::Status(453)),
            Error::Airplay(ratv_airplay::Error::MissingField("eventPort")),
            Error::Timeout,
        ] {
            assert!(!err.is_password_required(), "{err}");
            assert!(!err.is_password_rejected(), "{err}");
            assert!(!err.is_password_locked(), "{err}");
        }
        assert_eq!(
            locked.to_string(),
            "the device has locked the check of the AirPlay password"
        );
        assert_eq!(
            required.to_string(),
            "the device asks for the AirPlay password"
        );
        assert_eq!(
            rejected.to_string(),
            "the device did not accept the AirPlay password"
        );
    }

    #[cfg(feature = "mrp")]
    #[test]
    fn airplay_access_denied() {
        let denied = Error::Airplay(ratv_airplay::Error::AccessDenied);
        assert!(denied.is_access_denied());
        assert!(denied.is_rejected());
        assert!(!denied.is_auth());
        assert!(!denied.is_transient());
        assert!(!denied.is_password_required());
        assert!(!denied.is_password_rejected());
        assert!(!denied.is_password_locked());
        assert_eq!(
            denied.to_string(),
            "the device allows access only to people who share its home"
        );
        for err in [
            Error::Airplay(ratv_airplay::Error::Status(403)),
            Error::Airplay(ratv_airplay::Error::PasswordRequired),
            Error::Airplay(ratv_airplay::Error::PasswordRejected),
            Error::Airplay(ratv_airplay::Error::PasswordLocked),
            Error::Hap(ratv_hap::Error::UnexpectedState {
                expected: 2,
                got: None,
            }),
            Error::Timeout,
        ] {
            assert!(!err.is_access_denied(), "{err}");
        }
    }

    #[cfg(feature = "companion")]
    #[test]
    fn companion_access_denied() {
        let device = |code| {
            Error::Companion(ratv_companion::Error::Device {
                code,
                domain: String::new(),
                message: "Non-home access not allowed".to_owned(),
            })
        };
        let step = |source| Error::PairingStep {
            step: "pair-setup M2",
            skipped: Vec::new(),
            source: Box::new(source),
        };
        let denied = step(device(58_760));
        assert!(denied.is_access_denied());
        assert!(step(step(device(58_760))).is_access_denied());
        assert!(!denied.is_rejected());
        assert!(!denied.is_auth());
        assert!(!denied.is_transient());
        assert_eq!(
            denied.to_string(),
            "pair-setup M2: device error 58760: \"Non-home access not allowed\""
        );
        // Only as the cause of a pairing step, and only this code.
        assert!(!device(58_760).is_access_denied());
        assert!(!step(device(58_822)).is_access_denied());
        assert!(!step(device(-6776)).is_access_denied());
        assert!(
            !step(Error::Companion(ratv_companion::Error::InvalidField("_pd"))).is_access_denied()
        );
        assert!(!step(Error::Timeout).is_access_denied());
    }

    #[cfg(feature = "mrp")]
    #[test]
    fn mrp_device_code() {
        let code = ratv_mrp::proto::ErrorCodes::CouldNotFindNowPlayingClient as i32;
        let device = ratv_mrp::Error::Device {
            code,
            description: String::new(),
        };
        assert_eq!(Error::Mrp(device).mrp_device_code(), Some(code));
        assert_eq!(
            Error::Mrp(ratv_mrp::Error::Truncated).mrp_device_code(),
            None
        );
        let failed = Error::CommandFailed {
            send_error: 0,
            handler_status: 35,
        };
        assert_eq!(failed.mrp_device_code(), None);
        assert_eq!(Error::Disconnected.mrp_device_code(), None);
    }

    #[test]
    fn is_closed() {
        assert!(Error::Closed.is_closed());
        assert!(Error::Disconnected.is_closed());
        assert!(!Error::SendTimeout("x").is_closed());
        assert!(!Error::NoAnswer("x").is_closed());
        assert!(!Error::Timeout.is_closed());
        #[cfg(feature = "companion")]
        {
            assert!(step(Error::Disconnected).is_closed());
            assert!(step(step(Error::Closed)).is_closed());
            assert!(!step(Error::Timeout).is_closed());
        }
    }

    /// A failed pairing step with `source` as its cause.
    #[cfg(feature = "companion")]
    fn step(source: Error) -> Error {
        Error::PairingStep {
            step: "pair-verify M2",
            skipped: Vec::new(),
            source: Box::new(source),
        }
    }

    /// Each pairing step check gives the answer of the cause, also two steps deep.
    #[test]
    #[cfg(feature = "companion")]
    fn checks_use_cause_of_pairing_step() {
        use std::io::ErrorKind;

        type Check = fn(&Error) -> bool;
        let io = |kind| Error::Io(std::io::Error::from(kind));
        let checks: [(Check, Error); 9] = [
            (Error::is_not_reading, Error::SendTimeout("x")),
            (Error::is_not_reading, Error::QueueFull),
            (Error::is_closed, Error::Disconnected),
            (Error::is_refused, io(ErrorKind::ConnectionRefused)),
            (Error::is_network_down, io(ErrorKind::NetworkDown)),
            (Error::is_timeout, Error::Timeout),
            (Error::is_transient, Error::QueueFull),
            (Error::is_auth, Error::Hap(ratv_hap::Error::BadSignature)),
            (
                Error::is_other_device,
                Error::Hap(ratv_hap::Error::UnknownAccessory),
            ),
        ];
        for (check, cause) in checks {
            assert!(check(&cause), "{cause}");
            let text = cause.to_string();
            let nested = step(step(cause));
            assert!(check(&nested), "{text}");
        }
        assert!(!step(Error::Protocol("x")).is_transient());
        assert!(step(step(Error::Timeout)).is_stall());
        assert!(!step(step(Error::Disconnected)).is_stall());
    }

    /// An error that is not a pairing step gives itself.
    #[test]
    fn root_cause_of_other_error() {
        let error = Error::Timeout;
        assert!(core::ptr::eq(error.root_cause(), &raw const error));
    }

    /// A nested pairing step gives the innermost cause.
    #[test]
    #[cfg(feature = "companion")]
    fn root_cause_of_pairing_step() {
        let outer = step(step(Error::Timeout));
        let Error::PairingStep { source: middle, .. } = &outer else {
            panic!("not a pairing step");
        };
        let Error::PairingStep { source: inner, .. } = &**middle else {
            panic!("not a pairing step");
        };
        assert!(core::ptr::eq(outer.root_cause(), &raw const **inner));
    }

    #[test]
    fn is_too_large() {
        assert!(!Error::QueueFull.is_too_large());
        assert!(Error::InvalidArgument(Argument::MessageSize).is_too_large());
        assert!(!Error::InvalidArgument(Argument::PacketSize).is_too_large());
        #[cfg(feature = "companion")]
        assert!(Error::Companion(ratv_companion::Error::FrameTooLarge(1)).is_too_large());
    }

    #[test]
    fn is_refused() {
        let io = |kind| Error::Io(std::io::Error::from(kind));
        assert!(io(std::io::ErrorKind::ConnectionRefused).is_refused());
        assert!(!io(std::io::ErrorKind::TimedOut).is_refused());
        assert!(!Error::Timeout.is_refused());
        #[cfg(feature = "companion")]
        {
            assert!(step(io(std::io::ErrorKind::ConnectionRefused)).is_refused());
            assert!(!step(io(std::io::ErrorKind::TimedOut)).is_refused());
        }
    }

    #[test]
    fn is_not_reading() {
        for e in [Error::SendTimeout("x"), Error::QueueFull] {
            assert!(e.is_not_reading(), "{e}");
        }
        for e in [
            Error::Timeout,
            Error::NoAnswer("x"),
            Error::Closed,
            Error::Disconnected,
            Error::Io(std::io::Error::from(std::io::ErrorKind::TimedOut)),
        ] {
            assert!(!e.is_not_reading(), "{e}");
        }
        #[cfg(feature = "companion")]
        assert!(!step(Error::Timeout).is_not_reading());
    }

    #[test]
    fn is_timeout() {
        let io = |kind| Error::Io(std::io::Error::from(kind));
        for e in [
            Error::Timeout,
            Error::NoAnswer("x"),
            Error::SendTimeout("x"),
            io(std::io::ErrorKind::TimedOut),
        ] {
            assert!(e.is_timeout(), "{e}");
        }
        for e in [
            Error::QueueFull,
            Error::Closed,
            Error::Disconnected,
            io(std::io::ErrorKind::ConnectionRefused),
        ] {
            assert!(!e.is_timeout(), "{e}");
        }
        #[cfg(feature = "companion")]
        {
            let step = |source| Error::PairingStep {
                step: "pair-setup M2",
                skipped: Vec::new(),
                source: Box::new(source),
            };
            assert!(step(Error::Timeout).is_timeout());
            assert!(!step(Error::Closed).is_timeout());
        }
    }

    #[test]
    fn is_transient() {
        use std::io::ErrorKind;

        let io = |kind| Error::Io(std::io::Error::from(kind));
        for e in [
            Error::Closed,
            Error::Disconnected,
            Error::Timeout,
            Error::NoAnswer("x"),
            Error::SendTimeout("x"),
            Error::QueueFull,
            io(ErrorKind::TimedOut),
            io(ErrorKind::ConnectionRefused),
            io(ErrorKind::NetworkUnreachable),
            io(ErrorKind::HostUnreachable),
            io(ErrorKind::NetworkDown),
            io(ErrorKind::ConnectionReset),
            io(ErrorKind::ConnectionAborted),
            io(ErrorKind::BrokenPipe),
            io(ErrorKind::UnexpectedEof),
            io(ErrorKind::NotConnected),
            io(ErrorKind::AddrNotAvailable),
            Error::SiriActive,
            Error::Hap(ratv_hap::Error::Device(ratv_hap::DeviceError::Busy)),
            Error::Hap(ratv_hap::Error::Device(ratv_hap::DeviceError::Unavailable)),
            Error::Hap(ratv_hap::Error::Device(ratv_hap::DeviceError::Backoff(
                Some(5),
            ))),
        ] {
            assert!(e.is_transient(), "{e}");
        }
        for e in [
            Error::InvalidArgument(Argument::Volume),
            Error::NoEndpoints,
            Error::Protocol("x"),
            Error::TaskPanicked,
            Error::NoChapter,
            Error::VolumeNotAvailable,
            Error::Hap(ratv_hap::Error::BadSignature),
            Error::Hap(ratv_hap::Error::Device(ratv_hap::DeviceError::MaxTries)),
            Error::Hap(ratv_hap::Error::Device(ratv_hap::DeviceError::MaxPeers)),
            Error::Hap(ratv_hap::Error::Device(ratv_hap::DeviceError::Unknown)),
            Error::Hap(ratv_hap::Error::Device(
                ratv_hap::DeviceError::Authentication,
            )),
            Error::SiriDisabled,
            Error::SiriNotRecording,
            Error::SiriNoAudio,
            Error::SiriAsleep,
            Error::NoTextField,
            Error::CaptionsUnknown,
            io(ErrorKind::PermissionDenied),
        ] {
            assert!(!e.is_transient(), "{e}");
        }
        #[cfg(feature = "companion")]
        {
            assert!(step(Error::Timeout).is_transient());
            assert!(step(Error::Disconnected).is_transient());
            assert!(step(io(ErrorKind::ConnectionReset)).is_transient());
            let busy = ratv_hap::Error::Device(ratv_hap::DeviceError::Busy);
            assert!(step(Error::Companion(ratv_companion::Error::Hap(busy))).is_transient());
            assert!(!step(Error::Hap(ratv_hap::Error::BadProof)).is_transient());
            let backoff = ratv_hap::Error::Device(ratv_hap::DeviceError::Backoff(None));
            assert!(step(Error::Hap(backoff)).is_transient());
            let device = ratv_companion::Error::Device {
                code: 1,
                domain: String::new(),
                message: String::new(),
            };
            assert!(!Error::Companion(device).is_transient());
        }
        #[cfg(feature = "mrp")]
        {
            assert!(!Error::Airplay(ratv_airplay::Error::Status(403)).is_transient());
            let busy = ratv_hap::Error::Device(ratv_hap::DeviceError::Busy);
            assert!(Error::Airplay(ratv_airplay::Error::Hap(busy)).is_transient());
            let device = ratv_mrp::Error::Device {
                code: 1,
                description: String::new(),
            };
            assert!(!Error::Mrp(device).is_transient());
            let failed = Error::CommandFailed {
                send_error: 0,
                handler_status: 404,
            };
            assert!(!failed.is_transient());
            assert!(!Error::NotListed(ratv_mrp::proto::Command::Play).is_transient());
        }
        #[cfg(all(feature = "companion", feature = "mrp"))]
        assert!(Error::NotConnected(crate::Protocol::Mrp).is_transient());
    }

    #[test]
    fn is_network_down() {
        use std::io::ErrorKind;

        let io = |kind| Error::Io(std::io::Error::from(kind));
        for kind in [
            ErrorKind::NetworkUnreachable,
            ErrorKind::HostUnreachable,
            ErrorKind::NetworkDown,
        ] {
            assert!(io(kind).is_network_down(), "{kind}");
        }
        assert!(!io(ErrorKind::ConnectionRefused).is_network_down());
        assert!(!io(ErrorKind::TimedOut).is_network_down());
        assert!(!Error::Timeout.is_network_down());
        #[cfg(feature = "companion")]
        {
            assert!(step(io(ErrorKind::HostUnreachable)).is_network_down());
            assert!(!step(io(ErrorKind::TimedOut)).is_network_down());
        }
    }

    /// `EHOSTDOWN` has no `ErrorKind`, so it is found by its code.
    #[test]
    fn host_down_is_network_down() {
        let Some(code) = EHOSTDOWN else {
            return;
        };
        let err = Error::Io(std::io::Error::from_raw_os_error(code));
        assert!(err.is_network_down(), "{err}");
        assert!(err.is_transient(), "{err}");
        #[cfg(any(target_vendor = "apple", target_os = "linux", windows))]
        assert_eq!(
            EHOSTDOWN,
            Some(if cfg!(target_vendor = "apple") {
                64
            } else if cfg!(windows) {
                10064
            } else if cfg!(any(
                target_arch = "mips",
                target_arch = "mips32r6",
                target_arch = "mips64",
                target_arch = "mips64r6"
            )) {
                147
            } else if cfg!(any(target_arch = "sparc", target_arch = "sparc64")) {
                64
            } else {
                112
            })
        );
        // Another code is not covered.
        let other = Error::Io(std::io::Error::from_raw_os_error(code - 1));
        assert!(!other.is_network_down(), "{other}");
        let custom = Error::Io(std::io::Error::other("x"));
        assert!(!custom.is_network_down());
    }

    #[test]
    #[cfg(any(feature = "companion", feature = "mrp"))]
    fn is_stall() {
        assert!(Error::Timeout.is_stall());
        assert!(!Error::Disconnected.is_stall());
        #[cfg(feature = "companion")]
        {
            let step = |source| Error::PairingStep {
                step: "pair-verify M2",
                skipped: Vec::new(),
                source: Box::new(source),
            };
            assert!(step(Error::Timeout).is_stall());
            assert!(!step(Error::Disconnected).is_stall());
        }
    }
}
