//! One handle for a device: Companion and MRP together.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, SystemTime};

use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::Instant;
use tracing::Instrument;

use crate::companion::{
    self, Account, App, AppDetails, AttentionState, ButtonState, HidCommand, MediaControl,
    MediaControlFlags, SwipeDirection, TextField,
};
use crate::mrp::{
    self, Artwork, Button, ChapterJump, Command, LanguageOption, NowPlaying, PlaybackState,
    RepeatMode, ShuffleMode,
};
use crate::paused_skips::{self, PausedSkips};
use crate::{
    Argument, ClientOptions, Credentials, Error, PairOptions, SecretString, Siri, log, now_playing,
};

/// Gives back a wake claim of [`AppleTv::play_pause`] when dropped while
/// armed: when Menu fails or the call is dropped before Menu is answered.
struct WakeClaim<'a> {
    client: &'a companion::Client,
    armed: bool,
}

impl Drop for WakeClaim<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.client.undo_wake();
        }
    }
}

/// Where the device's services listen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Endpoints {
    /// `_companion-link._tcp` address.
    pub companion: Option<SocketAddr>,
    /// `_airplay._tcp` address, used for MRP.
    pub airplay: Option<SocketAddr>,
}

impl Endpoints {
    /// Endpoints with the Companion and the AirPlay address.
    /// The Companion address comes first. To set the addresses by name,
    /// start from `Endpoints::default()` and set the public fields.
    #[must_use]
    pub const fn new(companion: Option<SocketAddr>, airplay: Option<SocketAddr>) -> Self {
        Self { companion, airplay }
    }
}

/// Checks that code outside the crate cannot build [`Endpoints`] with a
/// struct literal.
///
/// ```compile_fail
/// let _ = ratv::Endpoints { companion: None, airplay: None };
/// ```
///
/// The same values with [`Endpoints::new`] compile.
///
/// ```
/// let _ = ratv::Endpoints::new(None, None);
/// ```
#[cfg(doctest)]
struct EndpointsLiteral;

#[cfg(feature = "discovery")]
impl From<&crate::discovery::Device> for Endpoints {
    fn from(d: &crate::discovery::Device) -> Self {
        use crate::discovery::ServiceKind;
        Self {
            companion: d.socket_addr(ServiceKind::Companion),
            airplay: d.socket_addr(ServiceKind::AirPlay),
        }
    }
}

/// A protocol of [`AppleTv`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Protocol {
    /// Companion, at [`Endpoints::companion`].
    Companion,
    /// MRP, at [`Endpoints::airplay`].
    Mrp,
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Companion => "Companion",
            Self::Mrp => "MRP",
        })
    }
}

/// Checks that code outside the crate cannot match [`Protocol`] without a
/// wildcard arm.
///
/// ```compile_fail
/// fn name(p: ratv::Protocol) -> &'static str {
///     match p {
///         ratv::Protocol::Companion => "Companion",
///         ratv::Protocol::Mrp => "MRP",
///     }
/// }
/// ```
///
/// The same match with a wildcard arm compiles.
///
/// ```
/// fn name(p: ratv::Protocol) -> &'static str {
///     match p {
///         ratv::Protocol::Companion => "Companion",
///         ratv::Protocol::Mrp => "MRP",
///         _ => "other",
///     }
/// }
/// ```
#[cfg(doctest)]
struct ProtocolMatch;

/// Starts pairing. The device shows a PIN when this returns.
///
/// A device that requires an AirPlay password shows no PIN: finish with
/// [`PinPrompt::finish_with_password`] then.
///
/// Fails, with nothing shown on the device, when "Allow Access" in its
/// AirPlay settings is "Only People Sharing This Home".
/// `Device::pairing_disabled` of a scan tells it.
/// [`Error::is_access_denied`] is true for the error.
///
/// Uses Companion if `endpoints` has it, else AirPlay. Credentials from
/// Companion pairing work for both protocols on the tested tvOS versions.
/// Fails with [`Error::InvalidArgument`] if `options.timeout` is zero or
/// `options.name` has a control character.
pub async fn pair(endpoints: &Endpoints, options: &PairOptions) -> Result<PinPrompt, Error> {
    options.check()?;
    let prompt = match (endpoints.companion, endpoints.airplay) {
        (Some(addr), _) => Prompt::Companion(companion::pair(addr, options).await?),
        (None, Some(addr)) => Prompt::Mrp(mrp::pair(addr, options).await?),
        (None, None) => return Err(Error::NoEndpoints),
    };
    Ok(PinPrompt(prompt))
}

/// Pairing that waits for the PIN shown on the device, or for the AirPlay
/// password of a device that requires one, from [`pair`].
#[derive(Debug)]
pub struct PinPrompt(Prompt);

#[derive(Debug)]
enum Prompt {
    Companion(companion::PinPrompt<TcpStream>),
    Mrp(mrp::PinPrompt),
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
        match self.0 {
            Prompt::Companion(p) => p.finish(pin).await,
            Prompt::Mrp(p) => p.finish(pin).await,
        }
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
        match self.0 {
            Prompt::Companion(p) => p.finish_with_password(password).await,
            Prompt::Mrp(p) => p.finish_with_password(password).await,
        }
    }
}

/// Remote control key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[allow(missing_docs, reason = "each name says what the item is")]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Select,
    Menu,
    Home,
    /// Behavior depends on the app: some go to the Home Screen, some do nothing.
    TopMenu,
    PlayPause,
    VolumeUp,
    VolumeDown,
    Sleep,
    Wake,
    Guide,
    /// Companion code 15. Needs Companion. The page up button and the
    /// channel up button of the iPhone remote both send it. On tvOS 27.3 it
    /// showed nothing while a video played, and nothing in a list.
    PageUp,
    /// Companion code 16. Needs Companion. The page down button and the
    /// channel down button of the iPhone remote both send it. On tvOS 27.3
    /// it showed nothing while a video played, and nothing in a list.
    PageDown,
    /// The key of the Mute button of the iPhone remote, Companion code 18.
    /// The iPhone shows that button only while the media control flags have
    /// the volume bit ([`MediaControlFlags::VOLUME`]). This key is sent in
    /// every state. On tvOS 27.3 the first press muted the content and the
    /// second press ended the mute. Over MRP it is the button `Mute`, which
    /// did the same on an AppleTV18,1 with tvOS 27.3.
    Mute,
    /// The key of the Power button of the iPhone remote, Companion code 19.
    /// Needs Companion. The iPhone shows that button only for some devices.
    /// This key is sent to every device. On tvOS 27.3 a press opened Control
    /// Center, a hold of 2 s put the device to sleep, and a press while
    /// asleep woke it. A wake by this key is not seen in the power state
    /// that this library reports. [`AppleTv::turn_on`] and
    /// [`AppleTv::turn_off`] are the calls that track the power state.
    Power,
    Screensaver,
    /// Starts Siri.
    Siri,
}

impl Key {
    const fn hid(self) -> Option<HidCommand> {
        Some(match self {
            Self::Up => HidCommand::Up,
            Self::Down => HidCommand::Down,
            Self::Left => HidCommand::Left,
            Self::Right => HidCommand::Right,
            Self::Select => HidCommand::Select,
            Self::Menu => HidCommand::Menu,
            Self::Home => HidCommand::Home,
            Self::PlayPause => HidCommand::PlayPause,
            Self::VolumeUp => HidCommand::VolumeUp,
            Self::VolumeDown => HidCommand::VolumeDown,
            Self::Sleep => HidCommand::Sleep,
            Self::Wake => HidCommand::Wake,
            Self::Guide => HidCommand::Guide,
            Self::PageUp => HidCommand::PageUp,
            Self::PageDown => HidCommand::PageDown,
            Self::Mute => HidCommand::Mute,
            Self::Power => HidCommand::Power,
            Self::Screensaver => HidCommand::Screensaver,
            Self::Siri => HidCommand::Siri,
            Self::TopMenu => return None,
        })
    }

    const fn button(self) -> Option<Button> {
        Some(match self {
            Self::Up => Button::Up,
            Self::Down => Button::Down,
            Self::Left => Button::Left,
            Self::Right => Button::Right,
            Self::Select => Button::Select,
            Self::Menu => Button::Menu,
            Self::Home => Button::Home,
            Self::TopMenu => Button::TopMenu,
            Self::PlayPause => Button::PlayPause,
            Self::VolumeUp => Button::VolumeUp,
            Self::VolumeDown => Button::VolumeDown,
            Self::Sleep => Button::Suspend,
            Self::Wake => Button::Wakeup,
            Self::Mute => Button::Mute,
            Self::Guide | Self::PageUp | Self::PageDown | Self::Power | Self::Screensaver => {
                return None;
            }
            Self::Siri => Button::Siri,
        })
    }
}

/// Checks that [`Key`] has no channel keys.
///
/// ```compile_fail
/// let _ = ratv::Key::ChannelUp;
/// ```
///
/// The page keys compile.
///
/// ```
/// let _ = ratv::Key::PageUp;
/// ```
#[cfg(doctest)]
struct KeyChannel;

/// Key held down with [`AppleTv::key_down`].
///
/// Call [`release`](Self::release) to release the key and to know whether
/// the release failed. When this is dropped without `release`, the release
/// is queued. Releases skip the outbox size limit. It holds a client clone,
/// so dropping the other clones does not stop the connection.
#[must_use = "the key is released when this is dropped"]
#[derive(Debug)]
#[non_exhaustive]
pub enum KeyHold {
    /// Held over Companion.
    Companion(companion::ButtonHold),
    /// Held over MRP.
    Mrp(mrp::ButtonHold),
}

/// Checks at compile time that [`KeyHold`] can move to another task.
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<KeyHold>();
};

impl KeyHold {
    /// Releases the key over the protocol of the press. Fails with
    /// [`Error::Closed`] if that connection closed. Over Companion, it can
    /// fail with the other errors of [`companion::Client::request`]. A
    /// Companion release that was not sent in time ([`Error::SendTimeout`])
    /// is queued again.
    /// Over MRP, and for [`Key::Screensaver`], the device does not answer,
    /// so `Ok` only means that the release was queued.
    pub async fn release(self) -> Result<(), Error> {
        match self {
            Self::Companion(h) => h.release().await,
            Self::Mrp(h) => h.release().await,
        }
    }
}

/// Client chosen for a call: Companion with `A`, or MRP with `B`.
enum Route<'a, A, B> {
    Companion(&'a companion::Client, A),
    Mrp(&'a mrp::Client, B),
}

/// Settings of a handle, from [`ClientOptions`].
#[derive(Debug)]
struct Policy {
    /// See [`ClientOptions::state_wait`].
    state_wait: Duration,
    /// See [`ClientOptions::skip_only_apps`].
    skip_only_apps: Box<[String]>,
    /// See [`ClientOptions::seek_skips_while_paused`].
    seek_skips_while_paused: bool,
    /// See [`ClientOptions::play_pause_key_when_nothing_plays`].
    play_pause_key_when_nothing_plays: bool,
}

impl Policy {
    fn new(options: &ClientOptions) -> Arc<Self> {
        Arc::new(Self {
            state_wait: options.state_wait,
            skip_only_apps: options.skip_only_apps.clone().into_boxed_slice(),
            seek_skips_while_paused: options.seek_skips_while_paused,
            play_pause_key_when_nothing_plays: options.play_pause_key_when_nothing_plays,
        })
    }
}

/// True if the app has no handler for the command.
const fn is_unsupported(result: &Result<(), Error>) -> bool {
    matches!(
        result,
        Err(Error::CommandFailed {
            handler_status: 404,
            ..
        })
    )
}

/// What the current app says about a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Support {
    Yes,
    No,
    /// MRP is not open, or the app sent no command list.
    Unknown,
}

impl Support {
    /// See [`NowPlaying::listed`].
    fn of(np: &NowPlaying, command: Command) -> Self {
        match np.listed(command) {
            Some(true) => Self::Yes,
            Some(false) => Self::No,
            None => Self::Unknown,
        }
    }
}

/// What the last `begin_*` call did, per direction (rewind, fast forward).
#[derive(Debug, Default)]
struct Scrubs([AtomicU8; 2]);

impl Scrubs {
    const UNKNOWN: u8 = 0;
    const SKIPPED: u8 = 1;
    const STARTED: u8 = 2;

    fn set(&self, forward: bool, state: u8) {
        self.0[usize::from(forward)].store(state, Ordering::Relaxed);
    }

    /// Returns the state and sets it back to unknown.
    fn take(&self, forward: bool) -> u8 {
        self.0[usize::from(forward)].swap(Self::UNKNOWN, Ordering::Relaxed)
    }
}

/// A connected Apple TV.
///
/// [`AppleTv::connect`] opens both protocols in parallel, returns when both
/// have connected or failed, and keeps the ones that connect.
/// [`AppleTv::connect_missing`] adds the others later. Each method uses the
/// protocol that supports it:
///
/// | Feature | Protocol |
/// |---------|----------|
/// | keys | Companion, else MRP |
/// | play, pause, play/pause, next, previous, skip, fast forward, rewind | MRP, else Companion |
/// | seek, stop, shuffle, repeat, speed, rating, like, languages, chapters, queue, Apple Music songs, artwork, volume state, mute | MRP |
/// | now playing | MRP, with Companion merged in, else Companion |
/// | volume | MRP, else Companion |
/// | power, apps, accounts, text input (`text`, `text_field`, `set_text`, `append_text`, `delete_text`, `clear_text`), swipe, swipe by direction, tap, captions toggle | Companion |
/// | media control flags, Guide key support | Companion |
/// | output device list (`mrp::Volume::outputs`) | MRP |
/// | Siri | Companion, else MRP |
///
/// Clones share the connections. If one protocol closes, calls that the
/// other protocol supports use the other one. Dropping the last clone closes
/// the connections in the background, within 1 s, while the runtime runs; see
/// [`companion::Client`] and [`mrp::Client`]. Clones of the clients from
/// [`companion`](Self::companion) and [`mrp`](Self::mrp), handles from
/// [`connect_missing`](Self::connect_missing), a [`Siri`] and a [`KeyHold`]
/// keep the connection of their protocol open too. Call
/// [`close`](Self::close) to wait for the close.
///
/// Playback calls check [`NowPlaying::commands`]. If the app does not list a
/// command, they use another way to do the same, for example a key press.
/// Shuffle and repeat calls fail with [`Error::NotListed`] instead. Without a
/// command list, these calls send the command.
/// The chapter calls seek to the chapter start when the command is not
/// listed, also without a command list.
/// [`set_playback_rate`](Self::set_playback_rate) sends only rates the app
/// lists, and fails with [`Error::NotListed`] otherwise, also without a
/// command list.
/// Right after the MRP connect, they first wait until the list arrives, at
/// most [`ClientOptions::state_wait`]. [`wait_for_state`](Self::wait_for_state)
/// waits in the same way.
///
/// ```no_run
/// # async fn run(endpoints: ratv::Endpoints, credentials: ratv::Credentials) -> Result<(), ratv::Error> {
/// use ratv::{AppleTv, ClientOptions, Key};
///
/// let tv = AppleTv::connect(&endpoints, &credentials, &ClientOptions::default()).await?;
/// tv.press(Key::Select).await?;
/// tv.click(Key::Home).await?;
/// tv.pause().await?;
/// println!("{:?}", tv.now_playing().borrow().title);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct AppleTv {
    companion: Option<companion::Client>,
    mrp: Option<mrp::Client>,
    scrubs: Arc<Scrubs>,
    paused: Arc<PausedSkips>,
    policy: Arc<Policy>,
    /// Now playing: merged when Companion connected, else from MRP. After
    /// Companion closes, MRP data only.
    now_playing: watch::Receiver<NowPlaying>,
    /// Task that merges MRP and Companion now playing.
    merge: Option<Arc<now_playing::MergeTask>>,
    /// Connect errors of the protocols that are not connected.
    companion_error: Option<Arc<Error>>,
    mrp_error: Option<Arc<Error>>,
}

impl AppleTv {
    /// Connects to all given endpoints in parallel.
    ///
    /// Succeeds if at least one protocol connects. Fails with the Companion
    /// error, else the MRP error, if none does, or with
    /// [`Error::NoEndpoints`] if no endpoint is given. On success, see
    /// [`connect_error`](Self::connect_error) for the protocol that failed.
    /// Fails with [`Error::InvalidArgument`] before it connects if `options`
    /// has a time limit of zero or an empty `airplay_password`.
    ///
    /// If this future is dropped before it ends, MRP that is still
    /// connecting closes at once, without TEARDOWN. Companion that is still
    /// connecting closes at once during pair-verify, else as when its client
    /// is dropped. A protocol that is connected closes as when its client is
    /// dropped.
    pub async fn connect(
        endpoints: &Endpoints,
        credentials: &Credentials,
        options: &ClientOptions,
    ) -> Result<Self, Error> {
        options.check()?;
        async {
            let (companion, mrp) =
                connect_clients(endpoints, credentials, options, true, true).await;
            let companion = split(Protocol::Companion, companion);
            let mrp = split(Protocol::Mrp, mrp);
            let tv = Self::assemble(
                companion,
                mrp,
                Arc::default(),
                Arc::default(),
                Policy::new(options),
            )?;
            tv.log_connect();
            Ok(tv)
        }
        .instrument(log::session("apple tv", None))
        .await
    }

    /// Makes a handle from clients that were connected on their own, for
    /// example with [`companion::Client::connect`] and [`mrp::Client::connect`].
    /// Both must be connected to the same device. Uses
    /// [`ClientOptions::state_wait`], [`ClientOptions::skip_only_apps`],
    /// [`ClientOptions::seek_skips_while_paused`] and
    /// [`ClientOptions::play_pause_key_when_nothing_plays`] from `options`; playback
    /// and volume calls wait as after [`connect`](Self::connect), counted
    /// from the end of [`mrp::Client::connect`].
    /// [`connect_error`](Self::connect_error) is `None` for both protocols.
    ///
    /// A client that has closed is kept, as in a handle where that protocol
    /// closed. Fails with [`Error::NoEndpoints`] if both are `None`.
    ///
    /// Must be called inside a Tokio runtime: with Companion, it starts a
    /// task that merges now playing.
    pub fn from_clients(
        companion: Option<companion::Client>,
        mrp: Option<mrp::Client>,
        options: &ClientOptions,
    ) -> Result<Self, Error> {
        Self::assemble(
            (companion, None),
            (mrp, None),
            Arc::default(),
            Arc::default(),
            Policy::new(options),
        )
    }

    /// Connects the protocols that are not open (see [`is_open`](Self::is_open)),
    /// and returns a new handle with them and the open protocols of `self`.
    ///
    /// The open protocols stay connected. `self` and its clones do not get
    /// the new protocols, so replace them with the returned handle:
    ///
    /// - Do not [`close`](Self::close) `self`. It shares the open protocols with the new handle, so
    ///   they would close too.
    /// - Wait on [`closed`](Self::closed) of the new handle, so that a close of an added protocol
    ///   is seen.
    /// - Check [`now_playing_known`](Self::now_playing_known) again on the new handle. With a new
    ///   MRP connection it is false until MRP sent its first value; use
    ///   [`wait_now_playing_known`](Self::wait_now_playing_known).
    /// - Get [`now_playing`](Self::now_playing) and [`volume`](Self::volume) again from the new
    ///   handle. Receivers from `self` do not get data from the added protocols. They stay open
    ///   while their sender lives: an MRP receiver until MRP closes, a merged one until all clones
    ///   of `self` are dropped or all its protocols have closed.
    ///
    /// A closed protocol that does not connect again is not in the new handle.
    /// The new handle keeps [`ClientOptions::state_wait`],
    /// [`ClientOptions::skip_only_apps`],
    /// [`ClientOptions::seek_skips_while_paused`] and
    /// [`ClientOptions::play_pause_key_when_nothing_plays`] of `self`.
    ///
    /// Fails with [`Error::InvalidArgument`] if `options` has a time limit of
    /// zero or an empty `airplay_password`, also when all protocols are open.
    ///
    /// If this future is dropped before it ends, a protocol that is still
    /// connecting closes as in [`connect`](Self::connect). The open protocols
    /// of `self` stay open.
    ///
    /// Returns `None` if all protocols are open. Fails with the Companion
    /// error, else the MRP error, if no missing protocol connects, and with
    /// [`Error::NoEndpoints`] if no missing protocol has an endpoint. On
    /// failure, a protocol of `self` that closed is still in it, so
    /// [`closed`](Self::closed) returns at once. A protocol that never
    /// connected gives no event. Wait before trying again. On success,
    /// [`connect_error`](Self::connect_error) has the errors of the protocols
    /// that are still missing.
    ///
    /// ```no_run
    /// # async fn run(mut tv: ratv::AppleTv, endpoints: ratv::Endpoints, credentials: ratv::Credentials) -> Result<(), ratv::Error> {
    /// use ratv::{ClientOptions, Error, Protocol};
    ///
    /// if !tv.is_open(Protocol::Companion) || !tv.is_open(Protocol::Mrp) {
    ///     let options = ClientOptions::default();
    ///     let result = tv.connect_missing(&endpoints, &credentials, &options).await;
    ///     // The device does not offer the missing protocol: keep `tv`. If a
    ///     // protocol closed, `closed()` returns at once, so wait before the
    ///     // next try.
    ///     if let Err(Error::NoEndpoints) = result {
    ///         return Ok(());
    ///     }
    ///     if let Some(new) = result? {
    ///         // Not `tv.close()`: the old handle shares the open protocol.
    ///         tv = new;
    ///         // Get these again, and stop the tasks that use the old ones.
    ///         let now_playing = tv.now_playing();
    ///         let volume = tv.volume();
    ///         let closed = tv.closed();
    /// #       drop((now_playing, volume, closed));
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn connect_missing(
        &self,
        endpoints: &Endpoints,
        credentials: &Credentials,
        options: &ClientOptions,
    ) -> Result<Option<Self>, Error> {
        options.check()?;
        let (companion, mrp) = (self.open_companion(), self.open_mrp());
        if companion.is_some() && mrp.is_some() {
            return Ok(None);
        }
        self.connect_missing_inner(endpoints, credentials, options, companion, mrp)
            .instrument(log::session("apple tv", None))
            .await
    }

    async fn connect_missing_inner(
        &self,
        endpoints: &Endpoints,
        credentials: &Credentials,
        options: &ClientOptions,
        companion: Option<&companion::Client>,
        mrp: Option<&mrp::Client>,
    ) -> Result<Option<Self>, Error> {
        let (new_companion, new_mrp) = connect_clients(
            endpoints,
            credentials,
            options,
            companion.is_none(),
            mrp.is_none(),
        )
        .await;
        let (new_companion, companion_error) = split(Protocol::Companion, new_companion);
        let (new_mrp, mrp_error) = split(Protocol::Mrp, new_mrp);
        if new_companion.is_none() && new_mrp.is_none() {
            return Err(first_error(companion_error, mrp_error));
        }
        // A new MRP connection has no scrub state and no seeks yet.
        let (scrubs, paused) = if new_mrp.is_some() {
            (Arc::default(), Arc::default())
        } else {
            (self.scrubs.clone(), self.paused.clone())
        };
        let tv = Self::assemble(
            (
                new_companion.or_else(|| companion.cloned()),
                companion_error,
            ),
            (new_mrp.or_else(|| mrp.cloned()), mrp_error),
            scrubs,
            paused,
            self.policy.clone(),
        )?;
        tv.log_connect();
        Ok(Some(tv))
    }

    /// Builds the handle from the clients and connect errors. Fails if no
    /// protocol is connected.
    fn assemble(
        (companion, companion_error): (Option<companion::Client>, Option<Arc<Error>>),
        (mrp, mrp_error): (Option<mrp::Client>, Option<Arc<Error>>),
        scrubs: Arc<Scrubs>,
        paused: Arc<PausedSkips>,
        policy: Arc<Policy>,
    ) -> Result<Self, Error> {
        let (now_playing, merge) = match (&companion, &mrp) {
            (Some(c), m) => {
                let (rx, task) = now_playing::spawn(
                    m.as_ref().map(mrp::Client::now_playing),
                    c.now_playing(),
                    c.now_playing_known(),
                );
                (rx, Some(Arc::new(task)))
            }
            (None, Some(m)) => (m.now_playing(), None),
            (None, None) => return Err(first_error(companion_error, mrp_error)),
        };
        Ok(Self {
            companion,
            mrp,
            scrubs,
            paused,
            policy,
            now_playing,
            merge,
            companion_error,
            mrp_error,
        })
    }

    fn log_connect(&self) {
        let (companion, mrp) = (self.companion.is_some(), self.mrp.is_some());
        if let Some(err) = self.companion_error.as_ref().or(self.mrp_error.as_ref()) {
            tracing::debug!(%err, companion, mrp, "one protocol failed to connect");
        } else {
            tracing::debug!(companion, mrp, "connected");
        }
    }

    /// True if `protocol` is connected and has not closed.
    #[must_use]
    pub fn is_open(&self, protocol: Protocol) -> bool {
        match protocol {
            Protocol::Companion => self.open_companion().is_some(),
            Protocol::Mrp => self.open_mrp().is_some(),
        }
    }

    fn open_companion(&self) -> Option<&companion::Client> {
        self.companion.as_ref().filter(|c| c.is_connected())
    }

    fn open_mrp(&self) -> Option<&mrp::Client> {
        self.mrp.as_ref().filter(|m| m.is_connected())
    }

    /// Why `protocol` did not connect in [`connect`](Self::connect) or
    /// [`connect_missing`](Self::connect_missing).
    ///
    /// `None` if it connected or had no endpoint. Use [`Error::is_refused`]
    /// to see if the port may have changed.
    #[must_use]
    pub fn connect_error(&self, protocol: Protocol) -> Option<&Error> {
        match protocol {
            Protocol::Companion => self.companion_error.as_deref(),
            Protocol::Mrp => self.mrp_error.as_deref(),
        }
    }

    /// Companion client, if it connected. It may have closed since:
    /// check with [`is_open`](Self::is_open).
    #[must_use]
    pub const fn companion(&self) -> Option<&companion::Client> {
        self.companion.as_ref()
    }

    /// MRP client, if it connected. It may have closed since:
    /// check with [`is_open`](Self::is_open).
    #[must_use]
    pub const fn mrp(&self) -> Option<&mrp::Client> {
        self.mrp.as_ref()
    }

    fn need_companion(&self) -> Result<&companion::Client, Error> {
        self.companion
            .as_ref()
            .ok_or(Error::NotConnected(Protocol::Companion))
    }

    fn need_mrp(&self) -> Result<&mrp::Client, Error> {
        self.mrp.as_ref().ok_or(Error::NotConnected(Protocol::Mrp))
    }

    /// Picks the client for a call that Companion does with `a` and MRP with `b`.
    ///
    /// An open connection is used before a closed one. If both are open or both
    /// are closed, MRP is used when `prefer_mrp` is true. A closed client
    /// returns [`Error::Closed`].
    fn route<A, B>(&self, prefer_mrp: bool, a: Option<A>, b: Option<B>) -> Option<Route<'_, A, B>> {
        let c = self.companion.as_ref().zip(a);
        let m = self.mrp.as_ref().zip(b);
        let use_mrp = match (&c, &m) {
            (None, None) => return None,
            (Some(_), None) => false,
            (None, Some(_)) => true,
            (Some((c, _)), Some((m, _))) => {
                let (c_open, m_open) = (c.is_connected(), m.is_connected());
                if c_open == m_open { prefer_mrp } else { m_open }
            }
        };
        if use_mrp {
            m.map(|(m, b)| Route::Mrp(m, b))
        } else {
            c.map(|(c, a)| Route::Companion(c, a))
        }
    }

    /// Route for a key: Companion first. A key can move the position, so
    /// this ends the chain of seeks while paused.
    fn key_route(&self, key: Key) -> Result<Route<'_, HidCommand, Button>, Error> {
        self.paused.end();
        self.route(false, key.hid(), key.button()).ok_or_else(|| {
            if key.button().is_none() {
                Error::NotConnected(Protocol::Companion)
            } else {
                Error::NotConnected(Protocol::Mrp)
            }
        })
    }

    /// What the device plays.
    ///
    /// MRP data. With Companion, state, rate and position change about 0.5 s
    /// sooner, and [`NowPlaying::artwork_data`] and
    /// [`NowPlaying::captions_enabled`] are set when both name the same item.
    /// Without MRP, only the Companion data: title, state, rate, position,
    /// duration, artwork and subtitles on or off, and the app when the app
    /// sends it (not all apps do). With both, the value is empty (equal to
    /// `NowPlaying::default()`) after Home when MRP has no title and
    /// Companion says that nothing plays, also if MRP still names an app or
    /// parts of an item. An app that MRP names after the last change of the
    /// Companion state or title is shown when it plays
    /// ([`PlaybackState::Playing`] or [`PlaybackState::Seeking`]). A change
    /// of only the Companion rate, or of only the MRP state, does not count.
    /// When the handle is made while Companion is known and empty, the first
    /// app that MRP names within 2 s does not count either.
    /// The value stays empty until the app plays, MRP sends its title, or
    /// Companion reports an item that is not stopped, for example while the
    /// app starts. If the app stops playing before MRP sends its title, the
    /// value is empty again.
    /// A first value that is not empty counts as a change.
    /// Over MRP alone, the first value counts as a change also when it is
    /// empty.
    /// When MRP closes, only the Companion data stays; when Companion closes,
    /// only the MRP data. When all its protocols have closed, the
    /// receiver keeps the last value and closes. A merged receiver also
    /// closes when all clones of this handle are dropped. Keep each
    /// `borrow()` short, and do not borrow another now playing receiver
    /// while you hold one: the merge reads them while it writes this one.
    #[must_use]
    pub fn now_playing(&self) -> watch::Receiver<NowPlaying> {
        self.now_playing.clone()
    }

    /// True if [`now_playing`](Self::now_playing) holds data from the
    /// device. Then an empty value means that nothing plays.
    ///
    /// With Companion, the merged value counts. While MRP is open, it is true
    /// once the value holds the first value that MRP sent, see
    /// [`mrp::Client::now_playing`](crate::mrp::Client::now_playing). Until
    /// then, the value has the Companion data and is not known, because MRP
    /// can know an item that Companion does not report, for example a paused
    /// one. Without open MRP, it is true once the value holds the answer to
    /// the now playing fetch during connect or the first Companion now
    /// playing event (see
    /// [`companion::Client::now_playing`](crate::companion::Client::now_playing)).
    /// When this returns true, a later read of `now_playing` sees that value
    /// or a newer one. After Companion closes, only a value MRP sent counts.
    ///
    /// Over MRP alone, it is true once MRP sent its first value, also when
    /// that value is empty. False when no protocol is open.
    #[must_use]
    pub fn now_playing_known(&self) -> bool {
        let mrp = self.open_mrp();
        if let Some(merge) = &self.merge {
            return (self.open_companion().is_some() || mrp.is_some()) && merge.is_known();
        }
        mrp.is_some_and(mrp::Client::now_playing_sent)
    }

    /// Waits until [`now_playing_known`](Self::now_playing_known) is true, at
    /// most `limit`. Returns its value. Returns `false` at once if no protocol
    /// is open, and before `limit` if all open protocols close.
    pub async fn wait_now_playing_known(&self, limit: Duration) -> bool {
        if self.open_companion().is_none() && self.open_mrp().is_none() {
            return false;
        }
        if let Some(merge) = &self.merge {
            // Ends with an error when the merge task ends.
            let mut known = merge.known();
            let _ = tokio::time::timeout(limit, known.wait_for(|&k| k)).await;
        } else if let Some(mut rx) = self.open_mrp().map(mrp::Client::now_playing) {
            // A receiver from the client has not seen the first value, so
            // this returns at once when it was sent.
            let _ = tokio::time::timeout(limit, rx.changed()).await;
        }
        self.now_playing_known()
    }

    /// Volume and mute state. Needs MRP. After MRP closes, it keeps the last
    /// value and closes. Without MRP, read the volume with
    /// [`companion::Client::volume`] on [`companion`](Self::companion).
    #[must_use]
    pub fn volume(&self) -> Option<watch::Receiver<mrp::Volume>> {
        self.mrp.as_ref().map(mrp::Client::volume)
    }

    /// Image of the current item. Needs MRP. See [`mrp::Client::artwork`].
    pub async fn artwork(&self, width: u32, height: u32) -> Result<Option<Artwork>, Error> {
        self.need_mrp()?.artwork(width, height).await
    }

    /// Presses and releases a key: a down and an up event.
    /// The two events are queued together, so both are sent or neither.
    /// Over Companion, the up event is not held back until the down event is
    /// answered, and the call then waits for both answers. When the events
    /// were not sent, it fails with an error where [`Error::is_not_sent`]
    /// is true. Else the result is the first of these that holds: the
    /// error answer to the down event,
    /// [`Error::Disconnected`] when the connection closed,
    /// [`Error::NoAnswer`] when the down event got no answer in time, else
    /// the result of the up event. See
    /// [`companion::Client::press`](crate::companion::Client::press).
    /// Over MRP, and for [`Key::Screensaver`], the device does not answer,
    /// so `Ok` only means that the message was queued.
    /// Over Companion, [`Key::Sleep`] and [`Key::Wake`] set and clear the
    /// sleep start that [`turn_on`](Self::turn_on) waits for, see
    /// [`companion::Client::press`](crate::companion::Client::press).
    pub async fn press(&self, key: Key) -> Result<(), Error> {
        match self.key_route(key)? {
            Route::Companion(c, hid) => c.press(hid).await,
            Route::Mrp(m, button) => m.press(button).await,
        }
    }

    /// Clicks a key. Over Companion this is one message, `_hidC` with
    /// `_hBtS` 0: the device makes the key down and the key up from it, and
    /// no release is sent. MRP has no such message, so over MRP this sends
    /// the down and the up event of the button, as [`press`](Self::press).
    /// The protocol is picked as for `press`: a key without a Companion
    /// code ([`Key::TopMenu`]) goes over MRP.
    /// Over MRP, and for [`Key::Screensaver`], the device does not answer,
    /// so `Ok` only means that the message was queued.
    /// Over Companion, a [`Key::Menu`] click ends a held Siri session, and
    /// a [`Key::Sleep`] or [`Key::Wake`] click sets or clears the sleep
    /// start that [`turn_on`](Self::turn_on) waits for, see
    /// [`companion::Client::click`](crate::companion::Client::click).
    pub async fn click(&self, key: Key) -> Result<(), Error> {
        match self.key_route(key)? {
            Route::Companion(c, hid) => c.click(hid).await,
            Route::Mrp(m, button) => m.press(button).await,
        }
    }

    /// Presses and releases a key two times fast.
    /// Over MRP, and for [`Key::Screensaver`], the device does not answer, so
    /// `Ok` only means that the messages were queued.
    /// When it fails, some of its 4 messages can still be sent, also with an
    /// error where [`Error::is_not_sent`] is true.
    pub async fn double_tap(&self, key: Key) -> Result<(), Error> {
        match self.key_route(key)? {
            Route::Companion(c, hid) => c.double_tap(hid).await,
            Route::Mrp(m, button) => m.double_tap(button).await,
        }
    }

    /// Opens the app switcher by double tapping [`Key::Home`].
    pub async fn app_switcher(&self) -> Result<(), Error> {
        self.double_tap(Key::Home).await
    }

    /// Opens the context menu of the focused item by holding [`Key::Select`] for 1 s.
    pub async fn context_menu(&self) -> Result<(), Error> {
        self.hold(Key::Select, Duration::from_secs(1)).await
    }

    /// Opens Control Center with a press of [`Key::Power`]. Needs Companion.
    /// On tvOS 27.3 the press opened Control Center. On a sleeping device it
    /// woke the device, and the reported power state did not show that
    /// wake. The iPhone remote opens Control Center with a hold of Home for
    /// 2 s.
    pub async fn control_center(&self) -> Result<(), Error> {
        self.press(Key::Power).await
    }

    /// Holds a key for `duration`. The key is released also if the
    /// returned future is dropped.
    /// Over MRP, and for [`Key::Screensaver`], the device does not answer,
    /// so `Ok` only means that the message was queued.
    pub async fn hold(&self, key: Key, duration: Duration) -> Result<(), Error> {
        match self.key_route(key)? {
            Route::Companion(c, hid) => c.hold(hid, duration).await,
            Route::Mrp(m, button) => m.hold(button, duration).await,
        }
    }

    /// Presses a key and keeps it down until the returned [`KeyHold`] is
    /// released or dropped. The release goes over the same protocol as the
    /// press. If the press was not sent ([`Error::is_not_sent`]), no
    /// release is sent either. If the returned future is dropped, or the
    /// Companion press fails after it may have been sent, the release is
    /// queued.
    /// Over MRP, and for [`Key::Screensaver`], the device does not answer,
    /// so `Ok` only means that the press was queued.
    pub async fn key_down(&self, key: Key) -> Result<KeyHold, Error> {
        match self.key_route(key)? {
            Route::Companion(c, hid) => c.button_down(hid).await.map(KeyHold::Companion),
            Route::Mrp(m, button) => m.button_down(button).await.map(KeyHold::Mrp),
        }
    }

    /// Sends a key down or up event. Each event takes the protocol that
    /// is open at the time of the call. An up event does not skip the
    /// outbox size limit. To hold a key, use [`key_down`](Self::key_down).
    /// Over MRP, and for [`Key::Screensaver`], the device does not answer, so
    /// `Ok` only means that the message was queued.
    pub async fn key(&self, key: Key, down: bool) -> Result<(), Error> {
        match self.key_route(key)? {
            Route::Companion(c, hid) => {
                let state = if down {
                    ButtonState::Down
                } else {
                    ButtonState::Up
                };
                c.button(hid, state).await
            }
            Route::Mrp(m, button) => m.button(button, down).await,
        }
    }

    /// Route for a playback call: MRP first, unless the app does not support it.
    fn media_route<A>(
        &self,
        support: Support,
        fallback: Option<A>,
    ) -> Result<Route<'_, A, ()>, Error> {
        self.route(support != Support::No, fallback, Some(()))
            .ok_or(Error::NotConnected(Protocol::Mrp))
    }

    /// Reads what the device plays, if MRP is open.
    fn with_now_playing<R>(&self, f: impl FnOnce(&NowPlaying) -> R) -> Option<R> {
        let m = self.open_mrp()?;
        Some(f(&m.now_playing().borrow()))
    }

    /// Time left of [`ClientOptions::state_wait`] after the MRP connect.
    /// `None` without open MRP or when the time is over.
    fn state_wait_left(&self) -> Option<(&mrp::Client, Duration)> {
        let m = self.open_mrp()?;
        let left = self
            .policy
            .state_wait
            .checked_sub(m.connected_at().elapsed())?;
        Some((m, left))
    }

    /// Right after the MRP connect, waits until the app's command list
    /// arrives in the MRP receiver, see [`ClientOptions::state_wait`].
    async fn wait_for_commands(&self) {
        let Some((m, left)) = self.state_wait_left() else {
            return;
        };
        let mut np = m.now_playing();
        let _ = tokio::time::timeout(left, np.wait_for(|n| !n.commands.is_empty())).await;
    }

    /// Right after the MRP connect, waits until the app's command list is in
    /// [`now_playing`](Self::now_playing), at most until
    /// [`ClientOptions::state_wait`] after the connect.
    ///
    /// Playback calls that check the list wait for it first, for example
    /// [`set_playback_rate`](Self::set_playback_rate) and
    /// [`set_repeat`](Self::set_repeat). Call this before you check the list
    /// yourself, for example with [`NowPlaying::accepts_rate`],
    /// [`NowPlaying::listed`] or [`NowPlaying::can_next_chapter`], so that
    /// the check and the call use the same list. The calls check the MRP
    /// list. `now_playing` has the same list, but it is empty when nothing
    /// plays after Home, see [`now_playing`](Self::now_playing).
    ///
    /// Returns at once without open MRP or when the time is over. Also
    /// returns when the list arrives or when `now_playing` closes. If MRP closes
    /// while Companion is open, it waits until the time is over. The list can
    /// stay empty, for example when nothing plays. Unlike
    /// [`wait_now_playing_known`](Self::wait_now_playing_known), this waits
    /// only for the command list, and only right after the MRP connect.
    pub async fn wait_for_state(&self) {
        // The merged value gets MRP data a bit after the MRP receiver, so a
        // list in the merged value is also in the MRP receiver.
        let Some((_, left)) = self.state_wait_left() else {
            return;
        };
        let mut np = self.now_playing.clone();
        let _ = tokio::time::timeout(left, np.wait_for(|n| !n.commands.is_empty())).await;
    }

    fn support(&self, command: Command) -> Support {
        self.with_now_playing(|np| Support::of(np, command))
            .unwrap_or(Support::Unknown)
    }

    /// Playback state. Uses the merged state, which changes sooner than the
    /// MRP state.
    fn state(&self) -> Option<PlaybackState> {
        if self.merge.is_some() {
            self.now_playing.borrow().state
        } else {
            self.with_now_playing(|np| np.state).flatten()
        }
    }

    /// True if playing, false if paused or stopped, `None` if not known.
    /// Uses the merged state, see [`state`](Self::state).
    fn playing(&self) -> Option<bool> {
        match self.state()? {
            PlaybackState::Playing => Some(true),
            PlaybackState::Paused | PlaybackState::Stopped => Some(false),
            _ => None,
        }
    }

    /// Sends `command`, or the Companion `fallback` if the app does not list `check`.
    async fn playback(
        &self,
        check: Command,
        command: Command,
        fallback: Option<MediaControl>,
    ) -> Result<(), Error> {
        self.paused.end();
        self.wait_for_commands().await;
        let support = self.support(check);
        match self.media_route(support, fallback)? {
            Route::Companion(c, f) => c.media(f).await,
            Route::Mrp(m, ()) => {
                let result = m.command(command).await;
                // Right after connect the command list may not be known yet.
                if support == Support::Unknown
                    && is_unsupported(&result)
                    && let Some(f) = fallback
                    && let Some(c) = self.open_companion()
                {
                    return c.media(f).await;
                }
                result
            }
        }
    }

    /// Toggles with the MRP command if the app lists it, else with the play/pause key.
    async fn toggle(&self) -> Result<(), Error> {
        self.paused.end();
        if self.support(Command::TogglePlayPause) == Support::Yes {
            self.need_mrp()?.command(Command::TogglePlayPause).await
        } else {
            self.press(Key::PlayPause).await
        }
    }

    /// Starts playback. When the app does not list Play and the device
    /// already plays, this sends nothing.
    pub async fn play(&self) -> Result<(), Error> {
        self.wait_for_commands().await;
        if self.support(Command::Play) == Support::No {
            return match self.playing() {
                Some(true) => Ok(()),
                _ => self.toggle().await,
            };
        }
        self.playback(Command::Play, Command::Play, Some(MediaControl::Play))
            .await
    }

    /// Pauses playback. When the app does not list Pause and the device is
    /// already paused or stopped, this sends nothing.
    pub async fn pause(&self) -> Result<(), Error> {
        self.wait_for_commands().await;
        if self.support(Command::Pause) == Support::No {
            return match self.playing() {
                Some(false) => Ok(()),
                _ => self.toggle().await,
            };
        }
        self.playback(Command::Pause, Command::Pause, Some(MediaControl::Pause))
            .await
    }

    /// Toggles play and pause.
    ///
    /// When Companion is open and [`last_power_state`](Self::last_power_state)
    /// is [`AttentionState::Screensaver`], this wakes the device with
    /// [`Key::Menu`] and does not toggle. Menu is sent at once. Then, right
    /// after the MRP connect, it waits for the app's command list as other
    /// playback calls do (see [`ClientOptions::state_wait`]), so that the
    /// now playing state is current. If playback is paused, it then resumes
    /// it as [`play`](Self::play) does. Otherwise only Menu is sent, also
    /// when the device sends no now playing data. When nothing plays, the
    /// wait lasts until the end of `state_wait`.
    ///
    /// From the start of the wake, `last_power_state` is
    /// [`AttentionState::Awake`] until the device sends a state, so only one
    /// of several calls at the same time wakes the device; the others toggle.
    /// If Menu fails, or the returned future is dropped before Menu is
    /// answered, the state goes back to the screensaver, unless the device
    /// sent a state since. If the device sent the screensaver state again
    /// during a failed wake, a later call can press Menu again.
    ///
    /// With [`ClientOptions::play_pause_key_when_nothing_plays`], this
    /// presses [`Key::PlayPause`] when nothing plays: MRP is open, has sent
    /// its first now playing value, and that value has no playback state, no
    /// title and an empty command list. The key goes to the app on the
    /// screen. The MRP command does not: with nothing playing it can start a
    /// song of the Music app behind another app, or do nothing. On the Home
    /// Screen, while no app holds an item, the key does nothing. The key is
    /// also pressed when an app holds a paused item that MRP does not report
    /// on a new connection.
    pub async fn play_pause(&self) -> Result<(), Error> {
        self.paused.end();
        if let Some(c) = self.open_companion()
            && c.claim_wake()
        {
            return self.leave_screensaver(c).await;
        }
        self.wait_for_commands().await;
        if self.nothing_plays() {
            tracing::debug!("play/pause while nothing plays: key");
            return self.press(Key::PlayPause).await;
        }
        let support = self.support(Command::TogglePlayPause);
        if support == Support::No {
            let command = match self.playing() {
                Some(true) => Command::Pause,
                _ => Command::Play,
            };
            if self.support(command) == Support::Yes {
                return self.need_mrp()?.command(command).await;
            }
            return self.press(Key::PlayPause).await;
        }
        match self.media_route(support, Some(HidCommand::PlayPause))? {
            Route::Companion(c, hid) => c.press(hid).await,
            Route::Mrp(m, ()) => {
                let result = m.command(Command::TogglePlayPause).await;
                // Right after connect the command list may not be known yet,
                // as in `playback`.
                if support == Support::Unknown
                    && is_unsupported(&result)
                    && let Some(c) = self.open_companion()
                {
                    return c.press(HidCommand::PlayPause).await;
                }
                result
            }
        }
    }

    /// True if the rule of
    /// [`ClientOptions::play_pause_key_when_nothing_plays`] applies: the
    /// option is on and the value that MRP sent has no item.
    fn nothing_plays(&self) -> bool {
        self.policy.play_pause_key_when_nothing_plays
            && self.open_mrp().is_some_and(|m| {
                m.now_playing_sent() && {
                    let np = m.now_playing();
                    let np = np.borrow();
                    np.state.is_none() && np.title.is_none() && np.commands.is_empty()
                }
            })
    }

    /// Wakes the device from the screensaver with Menu, waits for the now
    /// playing state, then calls [`play`](Self::play) if playback is paused.
    /// Called after a `claim_wake` that worked.
    async fn leave_screensaver(&self, c: &companion::Client) -> Result<(), Error> {
        let mut claim = WakeClaim {
            client: c,
            armed: true,
        };
        c.press(HidCommand::Menu).await?;
        claim.armed = false;
        self.wait_for_state().await;
        let paused = self.state() == Some(PlaybackState::Paused);
        tracing::debug!(paused, "play/pause in the screensaver");
        // Select only shows the progress bar after the wake; `play`
        // resumes. `play` waits for the command list only until the
        // same end of `state_wait`, so the waits do not add up.
        if paused { self.play().await } else { Ok(()) }
    }

    /// Next track.
    pub async fn next(&self) -> Result<(), Error> {
        let c = Command::NextTrack;
        self.playback(c, c, Some(MediaControl::NextTrack)).await
    }

    /// Previous track.
    pub async fn previous(&self) -> Result<(), Error> {
        let c = Command::PreviousTrack;
        self.playback(c, c, Some(MediaControl::PreviousTrack)).await
    }

    /// Stops playback. Pauses if the app does not support stop. Needs MRP.
    pub async fn stop(&self) -> Result<(), Error> {
        self.wait_for_commands().await;
        let support = self.support(Command::Stop);
        if support == Support::No {
            return self.pause().await;
        }
        let result = self.playback(Command::Stop, Command::Stop, None).await;
        // The command list may have arrived while waiting for the answer.
        if support == Support::Unknown
            && is_unsupported(&result)
            && self.support(Command::Stop) == Support::No
        {
            return self.pause().await;
        }
        result
    }

    /// Seeks to `position` seconds. Needs MRP. A position that is not finite
    /// gives [`Error::InvalidArgument`].
    ///
    /// While paused, a [`skip`](Self::skip) right after this builds on
    /// `position`, at least 0 and at most the known length, see
    /// [`skip`](Self::skip). The app can start playback after a seek while
    /// paused.
    pub async fn seek(&self, position: f64) -> Result<(), Error> {
        crate::finite(position, Argument::Position)?;
        match self.paused_view() {
            Some(view) => self.paused.seek(view, position, Instant::now()),
            None => self.paused.end(),
        }
        self.chain_seek(position).await
    }

    /// Sends a seek. If it fails or its future is dropped, this ends the
    /// chain of seeks while paused: the seek may not have been sent.
    async fn chain_seek(&self, position: f64) -> Result<(), Error> {
        let guard = self.paused.end_guard();
        let result = match self.need_mrp() {
            Ok(m) => m.seek(position).await,
            Err(err) => Err(err),
        };
        if result.is_ok() {
            guard.keep();
        }
        result
    }

    /// True if the app of `np` is in [`ClientOptions::skip_only_apps`].
    fn skip_only(&self, np: &NowPlaying) -> bool {
        np.app
            .as_deref()
            .is_some_and(|a| self.policy.skip_only_apps.iter().any(|s| s == a))
    }

    /// The values for a seek instead of a skip while paused, or `None` if
    /// it does not apply, see [`ClientOptions::seek_skips_while_paused`].
    fn paused_view(&self) -> Option<paused_skips::View> {
        if !self.policy.seek_skips_while_paused || self.state() != Some(PlaybackState::Paused) {
            return None;
        }
        self.with_now_playing(|np| {
            if self.skip_only(np)
                || Support::of(np, Command::SeekToPlaybackPosition) != Support::Yes
            {
                return None;
            }
            paused_skips::View::of(np, mrp::cocoa_time(SystemTime::now()))
        })
        .flatten()
    }

    /// Skips `seconds` forward, or backward if negative.
    /// Seeks instead if the app supports seeking but not skipping.
    /// A value that is not finite, or too large for a 32-bit float, gives
    /// [`Error::InvalidArgument`].
    ///
    /// Seeks while paused, by default. In the Apple TV app on tvOS 27.2.1,
    /// skips after a pause show no new position, but a seek moves. So while
    /// the item is paused, its position is known, MRP is open, the app lists
    /// [`Command::SeekToPlaybackPosition`] and the app is not in
    /// [`ClientOptions::skip_only_apps`], this seeks to the position plus
    /// `seconds`, at least 0 and at most the length when it is known.
    /// [`ClientOptions::seek_skips_while_paused`] turns this off.
    ///
    /// The device reports a seek up to about 1 s later. So a skip within 3 s
    /// of the last seek of a skip, [`seek`](Self::seek) or a chapter call
    /// builds on the target of that seek, if the item is the same and the
    /// reported position is at most 0.5 s outside the range of the start
    /// position and these targets. Such a seek that fails or is canceled, a
    /// skip or seek while not paused, a chapter call that sends the chapter
    /// command, and the key, touch and playback calls that can move the
    /// position end this. The clones of a handle share it.
    ///
    /// The app can start playback after a skip or seek while paused, also
    /// after a plain skip.
    pub async fn skip(&self, seconds: f64) -> Result<(), Error> {
        // MRP sends a 32-bit float. Checked here, so all ways behave the same.
        #[allow(clippy::cast_possible_truncation, reason = "MRP sends a 32-bit float")]
        crate::finite(f64::from(seconds as f32), Argument::Seconds)?;
        self.wait_for_commands().await;
        let Some(view) = self.paused_view() else {
            self.paused.end();
            return self.send_skip(seconds).await;
        };
        let to = self.paused.skip(view, seconds, Instant::now());
        tracing::debug!(seconds, to, "skip while paused: seek");
        self.chain_seek(to).await
    }

    /// Sends the skip, or seeks if the app supports seeking but not skipping.
    async fn send_skip(&self, seconds: f64) -> Result<(), Error> {
        let check = if seconds < 0.0 {
            Command::SkipBackward
        } else {
            Command::SkipForward
        };
        let support = self.support(check);
        if let Some(to) = self.seek_instead(support, seconds) {
            return self.seek(to).await;
        }
        match self.media_route(support, Some(MediaControl::SkipBy(seconds)))? {
            Route::Companion(c, f) => c.media(f).await,
            Route::Mrp(m, ()) => {
                let result = m.skip(seconds).await;
                // Right after connect the command list may not be known yet,
                // as in `playback`. It may have arrived while waiting for the
                // answer, so check for seeking again first.
                if support == Support::Unknown && is_unsupported(&result) {
                    if let Some(to) = self.seek_instead(self.support(check), seconds) {
                        return self.seek(to).await;
                    }
                    if let Some(c) = self.open_companion() {
                        return c.media(MediaControl::SkipBy(seconds)).await;
                    }
                }
                result
            }
        }
    }

    /// Target position when the app does not support the skip (`support`)
    /// but supports seeking, and the position is known.
    fn seek_instead(&self, support: Support, seconds: f64) -> Option<f64> {
        if support != Support::No || self.support(Command::SeekToPlaybackPosition) != Support::Yes {
            return None;
        }
        let pos = self
            .with_now_playing(|np| np.position(mrp::cocoa_time(SystemTime::now())))
            .flatten()?;
        Some((pos + seconds).max(0.0))
    }

    /// Starts fast forward. Stop it with [`end_fast_forward`](Self::end_fast_forward).
    ///
    /// Skips forward instead if the app supports skipping, and does not support
    /// fast forward or is in [`ClientOptions::skip_only_apps`]. The skip uses
    /// [`NowPlaying::skip_interval`] and acts as [`skip`](Self::skip). Do not
    /// call the begin and end of one direction at the same time.
    pub async fn begin_fast_forward(&self) -> Result<(), Error> {
        self.begin_scrub(
            Command::BeginFastForward,
            MediaControl::FastForwardBegin,
            true,
        )
        .await
    }

    /// Stops fast forward. Does nothing if
    /// [`begin_fast_forward`](Self::begin_fast_forward) skipped instead, also
    /// when the connection closed since.
    pub async fn end_fast_forward(&self) -> Result<(), Error> {
        self.end_scrub(
            Command::BeginFastForward,
            Command::EndFastForward,
            MediaControl::FastForwardEnd,
            true,
        )
        .await
    }

    /// Starts rewind. Stop it with [`end_rewind`](Self::end_rewind).
    ///
    /// Skips back instead, like [`begin_fast_forward`](Self::begin_fast_forward).
    pub async fn begin_rewind(&self) -> Result<(), Error> {
        self.begin_scrub(Command::BeginRewind, MediaControl::RewindBegin, false)
            .await
    }

    /// Stops rewind. Does nothing if [`begin_rewind`](Self::begin_rewind)
    /// skipped instead, also when the connection closed since.
    pub async fn end_rewind(&self) -> Result<(), Error> {
        self.end_scrub(
            Command::BeginRewind,
            Command::EndRewind,
            MediaControl::RewindEnd,
            false,
        )
        .await
    }

    /// Seconds to skip instead of `begin`, or `None` to use `begin`.
    fn skip_instead(&self, begin: Command, forward: bool) -> Option<f64> {
        self.with_now_playing(|np| {
            let skip = if forward {
                Command::SkipForward
            } else {
                Command::SkipBackward
            };
            let known_bad = self.skip_only(np);
            if Support::of(np, skip) != Support::Yes
                || (Support::of(np, begin) != Support::No && !known_bad)
            {
                return None;
            }
            let seconds = np.skip_interval(forward);
            Some(if forward { seconds } else { -seconds })
        })
        .flatten()
    }

    async fn begin_scrub(
        &self,
        begin: Command,
        fallback: MediaControl,
        forward: bool,
    ) -> Result<(), Error> {
        // Set before the first wait, so a canceled call leaves no old state.
        // Each state is set only after its command worked.
        self.scrubs.set(forward, Scrubs::UNKNOWN);
        self.wait_for_commands().await;
        if let Some(s) = self.skip_instead(begin, forward) {
            return self.scrub_skip(forward, s).await;
        }
        // A scrub moves the position. A skip instead keeps the chain of
        // seeks while paused, as `skip` does.
        self.paused.end();
        let support = self.support(begin);
        let result = match self.media_route(support, Some(fallback))? {
            Route::Companion(c, f) => c.media(f).await,
            Route::Mrp(m, ()) => {
                let result = m.command(begin).await;
                if !is_unsupported(&result) {
                    result
                } else if let Some(s) = self.skip_instead(begin, forward) {
                    // The command list may have arrived while waiting for the answer.
                    return self.scrub_skip(forward, s).await;
                } else if support == Support::Unknown
                    && let Some(c) = self.open_companion()
                {
                    // Right after connect the command list may not be known
                    // yet, as in `playback`.
                    c.media(fallback).await
                } else {
                    result
                }
            }
        };
        if result.is_ok() {
            self.scrubs.set(forward, Scrubs::STARTED);
        }
        result
    }

    /// Skips instead of a scrub. After a failed skip the state stays
    /// unknown, so the next end checks again. Then the next end does not
    /// return `Ok` when the connection is closed.
    async fn scrub_skip(&self, forward: bool, seconds: f64) -> Result<(), Error> {
        let result = self.skip(seconds).await;
        if result.is_ok() {
            self.scrubs.set(forward, Scrubs::SKIPPED);
        }
        result
    }

    /// Does the opposite of the last begin. If it is not known, checks `begin`
    /// again.
    async fn end_scrub(
        &self,
        begin: Command,
        end: Command,
        fallback: MediaControl,
        forward: bool,
    ) -> Result<(), Error> {
        match self.scrubs.take(forward) {
            Scrubs::SKIPPED => return Ok(()),
            Scrubs::STARTED => {}
            _ => {
                self.wait_for_commands().await;
                if self.skip_instead(begin, forward).is_some() {
                    return Ok(());
                }
            }
        }
        self.playback(begin, end, Some(fallback)).await
    }

    /// Sets the shuffle mode. Needs MRP. Fails with
    /// [`Error::NotListed`] and sends nothing if the app sent a command
    /// list without [`Command::ChangeShuffleMode`].
    pub async fn set_shuffle(&self, mode: ShuffleMode) -> Result<(), Error> {
        let m = self.need_mrp()?;
        self.check_listed(Command::ChangeShuffleMode).await?;
        m.set_shuffle(mode).await
    }

    /// Sets the repeat mode. Needs MRP. Fails with
    /// [`Error::NotListed`] and sends nothing if the app sent a command
    /// list without [`Command::ChangeRepeatMode`].
    pub async fn set_repeat(&self, mode: RepeatMode) -> Result<(), Error> {
        let m = self.need_mrp()?;
        self.check_listed(Command::ChangeRepeatMode).await?;
        m.set_repeat(mode).await
    }

    /// Fails with [`Error::NotListed`] if the app's command list does not have
    /// `command`. Right after the MRP connect, first waits for the list with
    /// [`wait_for_commands`](Self::wait_for_commands). Passes when the list is not known.
    async fn check_listed(&self, command: Command) -> Result<(), Error> {
        self.wait_for_commands().await;
        if self.support(command) == Support::No {
            return Err(Error::NotListed(command));
        }
        Ok(())
    }

    /// Changes to the next shuffle mode. Needs MRP. Fails with
    /// [`Error::NotListed`] and sends nothing if the app sent a command
    /// list without [`Command::AdvanceShuffleMode`].
    pub async fn cycle_shuffle(&self) -> Result<(), Error> {
        let m = self.need_mrp()?;
        let c = Command::AdvanceShuffleMode;
        self.check_listed(c).await?;
        m.command(c).await
    }

    /// Changes to the next repeat mode. Needs MRP. Fails with
    /// [`Error::NotListed`] and sends nothing if the app sent a command
    /// list without [`Command::AdvanceRepeatMode`].
    pub async fn cycle_repeat(&self) -> Result<(), Error> {
        let m = self.need_mrp()?;
        let c = Command::AdvanceRepeatMode;
        self.check_listed(c).await?;
        m.command(c).await
    }

    /// Next chapter. Needs MRP. See [`NowPlaying::chapters`], which is filled shortly
    /// after the item starts. Does what [`NowPlaying::next_chapter_jump`] gives
    /// for the MRP value ([`mrp::Client::now_playing`]).
    /// Fails with [`Error::NoChapter`] if that is `None`, see
    /// [`NowPlaying::can_next_chapter`], and with [`Error::Closed`] when MRP
    /// is closed. A check on [`now_playing`](Self::now_playing) can differ:
    /// its position can change a bit sooner, and it is empty when nothing
    /// plays after Home.
    ///
    /// A chapter call that seeks acts as [`seek`](Self::seek): while paused,
    /// a [`skip`](Self::skip) right after it builds on the chapter start.
    ///
    /// While paused, a call right after a skip or seek can use the position
    /// from before it.
    pub async fn next_chapter(&self) -> Result<(), Error> {
        self.chapter(Command::NextChapter, NowPlaying::next_chapter_jump)
            .await
    }

    /// Start of the current chapter, or the previous chapter in the first 3 s. Needs MRP.
    /// Does what [`NowPlaying::previous_chapter_jump`] gives for the MRP
    /// value, as [`next_chapter`](Self::next_chapter) does.
    /// Fails with [`Error::NoChapter`] if that is `None`, see
    /// [`NowPlaying::can_previous_chapter`], and with [`Error::Closed`] when
    /// MRP is closed.
    ///
    /// While paused, a call right after a skip or seek can use the position
    /// from before it.
    pub async fn previous_chapter(&self) -> Result<(), Error> {
        self.chapter(Command::PreviousChapter, NowPlaying::previous_chapter_jump)
            .await
    }

    /// Does what `jump` gives for the MRP now playing: sends `command`, or
    /// seeks with [`seek`](Self::seek).
    async fn chapter(
        &self,
        command: Command,
        jump: impl FnOnce(&NowPlaying, f64) -> Option<ChapterJump>,
    ) -> Result<(), Error> {
        self.wait_for_commands().await;
        let m = self.need_mrp()?;
        // The last value of a closed connection would give `NoChapter`.
        if !m.is_connected() {
            return Err(Error::Closed);
        }
        let now = mrp::cocoa_time(SystemTime::now());
        let jump = jump(&m.now_playing().borrow(), now).ok_or(Error::NoChapter)?;
        match jump {
            // As `seek`, so a skip right after it builds on `s`.
            ChapterJump::Seek(s) => self.seek(s).await,
            ChapterJump::Command => {
                self.paused.end();
                m.command(command).await
            }
        }
    }

    /// Turns on an audio or subtitle language. Needs MRP.
    /// See [`NowPlaying::audio_languages`] and [`NowPlaying::subtitle_languages`].
    pub async fn enable_language(&self, option: &LanguageOption) -> Result<(), Error> {
        self.need_mrp()?.enable_language(option).await
    }

    /// Turns off a language. Needs MRP. To turn off subtitles, use
    /// [`disable_subtitles`](Self::disable_subtitles), which also works when subtitles are automatic.
    pub async fn disable_language(&self, option: &LanguageOption) -> Result<(), Error> {
        self.need_mrp()?.disable_language(option).await
    }

    /// Holds Siri. Send the audio, then call [`Siri::finish`].
    ///
    /// Uses Companion, as the iPhone remote does, else MRP. Siri must be on
    /// in the device settings, see [`siri_enabled`](Self::siri_enabled). To choose, use
    /// [`companion::Client::start_siri`] or [`mrp::Client::start_siri`].
    /// Fails with [`Error::SiriActive`] while another [`Siri`] on the same
    /// protocol exists, over
    /// Companion with [`Error::SiriDisabled`] if Siri is off, and with
    /// [`Error::Closed`] if the protocol it uses is closed. Over MRP, audio is
    /// kept until the device records, see [`Error::SiriNotRecording`].
    ///
    /// Over Companion, the Siri key is clicked and then held down around the
    /// Siri session, as the iPhone remote does, and this call does not wait
    /// for the answer to `_siriStart`: a start error shows in the next
    /// [`Siri::send`], `Siri::push_pcm` or [`Siri::finish`]. Fails with
    /// [`Error::SiriAsleep`] if Companion reported that the device is asleep;
    /// MRP is not tried then. The Siri key is pressed and released, and no
    /// Siri session starts. After a wake, wait for the awake state first
    /// (see [`last_power_state`](Self::last_power_state)). A Menu key press
    /// or click over Companion ends the Siri session, see
    /// [`companion::Client::button`]; that includes
    /// the Menu press of [`play_pause`](Self::play_pause) on the
    /// screensaver. See [`companion::Client::start_siri`] for the time limits
    /// and for what is sent when a message of the start fails.
    pub async fn start_siri(&self) -> Result<Siri, Error> {
        match self.route(false, Some(()), Some(())) {
            Some(Route::Companion(c, ())) => c
                .start_siri(&companion::SiriOptions::default())
                .await
                .map(Siri::Companion),
            Some(Route::Mrp(m, ())) => m.start_siri().await.map(Siri::Mrp),
            None => Err(Error::NotConnected(Protocol::Companion)),
        }
    }

    /// Turns off subtitles. Needs MRP. For the captions button of the iPhone
    /// remote, see [`toggle_captions`](Self::toggle_captions).
    pub async fn disable_subtitles(&self) -> Result<(), Error> {
        self.need_mrp()?.disable_subtitles().await
    }

    /// Plays `NowPlaying::up_next[index]`. Needs MRP.
    pub async fn play_queue_item(&self, index: usize) -> Result<(), Error> {
        self.paused.end();
        self.need_mrp()?.play_queue_item(index).await
    }

    /// Replaces the queue of the Music app with Apple Music catalog songs
    /// and plays the song `songs.songs[songs.start]`. Needs MRP.
    ///
    /// See [`mrp::Client::play_apple_music_songs`] for the steps, the
    /// errors and the state of the device after a failed step.
    ///
    /// The song list and the start index are checked first, so they fail
    /// with [`Error::InvalidArgument`] also without MRP. The command list
    /// of the active app is not checked: the Music app gets the commands,
    /// also when another app is the active one.
    pub async fn play_apple_music_songs(
        &self,
        songs: &mrp::AppleMusicSongs<'_>,
    ) -> Result<(), Error> {
        songs.check()?;
        self.paused.end();
        self.need_mrp()?.play_apple_music_songs(songs).await
    }

    /// Sets the volume, 0.0 to 1.0. Fails with [`Error::VolumeNotAvailable`] if MRP
    /// reports that the device cannot change it. NaN gives
    /// [`Error::InvalidArgument`]; other values are limited to 0.0 to 1.0.
    /// Over MRP the call does not wait for an answer, so `Ok` only means that the message
    /// was queued.
    pub async fn set_volume(&self, volume: f32) -> Result<(), Error> {
        crate::volume_level(volume)?;
        self.check_volume().await?;
        match self
            .route(true, Some(()), Some(()))
            .ok_or(Error::NotConnected(Protocol::Mrp))?
        {
            Route::Companion(c, ()) => c.set_volume(volume).await,
            Route::Mrp(m, ()) => m.set_volume(volume).await,
        }
    }

    /// Sets the playback rate, 1.0 is normal speed. Needs MRP.
    /// Rates the app lists are in [`NowPlaying::supported_rates`], normal speeds in
    /// [`NowPlaying::playback_speeds`]. Apps handle other rates in their own way:
    /// the Apple TV app changes its fast forward speed, and Apple Podcasts skips to the
    /// next episode. So a rate that is not finite gives
    /// [`Error::InvalidArgument`], and a rate that [`NowPlaying::accepts_rate`]
    /// does not accept gives [`Error::NotListed`] with
    /// [`Command::ChangePlaybackRate`]. Neither is sent. A rate close to a listed
    /// rate sends the listed rate, see [`NowPlaying::listed_rate`]. To get
    /// back to normal speed after fast forward or rewind, use [`play`](Self::play). Without a
    /// command list from the app, no rate is accepted.
    pub async fn set_playback_rate(&self, rate: f32) -> Result<(), Error> {
        self.paused.end();
        crate::finite(f64::from(rate), Argument::Rate)?;
        self.wait_for_commands().await;
        self.need_mrp()?.set_playback_rate(rate).await
    }

    /// Rates the current item. Needs MRP. See [`NowPlaying::rating_range`].
    /// A rating that is not finite gives [`Error::InvalidArgument`].
    pub async fn set_rating(&self, rating: f32) -> Result<(), Error> {
        crate::finite(f64::from(rating), Argument::Rating)?;
        self.need_mrp()?.set_rating(rating).await
    }

    /// Likes the current item, or removes the like. Needs MRP.
    pub async fn set_liked(&self, liked: bool) -> Result<(), Error> {
        self.need_mrp()?.set_liked(liked).await
    }

    /// Dislikes the current item, or removes the dislike. Needs MRP.
    pub async fn set_disliked(&self, disliked: bool) -> Result<(), Error> {
        self.need_mrp()?.set_disliked(disliked).await
    }

    /// Mutes or unmutes the device. Needs MRP. Fails with [`Error::VolumeNotAvailable`]
    /// if the device cannot change the volume.
    /// The call does not wait for an answer, so `Ok` only means that the message was queued.
    pub async fn set_muted(&self, muted: bool) -> Result<(), Error> {
        self.check_volume().await?;
        self.need_mrp()?.set_muted(muted).await
    }

    /// Fails if MRP reports that the device cannot change the volume. Right after
    /// the MRP connect, waits for the volume state like
    /// [`wait_for_commands`](Self::wait_for_commands).
    async fn check_volume(&self) -> Result<(), Error> {
        let Some(m) = self.open_mrp() else {
            return Ok(());
        };
        let mut volume = m.volume();
        if let Some(left) = self
            .policy
            .state_wait
            .checked_sub(m.connected_at().elapsed())
        {
            let _ = tokio::time::timeout(left, volume.wait_for(|v| v.available.is_some())).await;
        }
        // MRP can close while this waits. Then `route` picks Companion, or MRP
        // gives `Closed`.
        if m.is_connected() && volume.borrow().available == Some(false) {
            return Err(Error::VolumeNotAvailable);
        }
        Ok(())
    }

    /// Power state, see [`AttentionState`]. Needs Companion.
    pub async fn power_state(&self) -> Result<AttentionState, Error> {
        self.need_companion()?.power_state().await
    }

    /// Last known power state, without a request. See
    /// [`companion::Client::last_power_state`].
    /// [`AttentionState::Unknown`] without an open Companion connection.
    #[must_use]
    pub fn last_power_state(&self) -> AttentionState {
        self.open_companion()
            .map_or(AttentionState::Unknown, companion::Client::last_power_state)
    }

    /// Wakes the device. Needs Companion. See [`companion::Client::turn_on`](crate::companion::Client::turn_on).
    pub async fn turn_on(&self) -> Result<(), Error> {
        self.need_companion()?.turn_on().await
    }

    /// Puts the device to sleep. Needs Companion.
    pub async fn turn_off(&self) -> Result<(), Error> {
        self.need_companion()?.turn_off().await
    }

    /// Turns the captions of the playing item on or off, as the captions
    /// button of the iPhone remote does. Needs Companion.
    ///
    /// Reads the caption state from the Companion now playing value, not
    /// from [`now_playing`](Self::now_playing), and fails with
    /// [`Error::CaptionsUnknown`] when the device did not report one. A
    /// device with a source version below 600.20 gets media control
    /// command 13, and the state is not read. See
    /// [`companion::Client::toggle_captions`]. The subtitle calls, for
    /// example [`disable_subtitles`](Self::disable_subtitles), use MRP and
    /// can differ per app.
    pub async fn toggle_captions(&self) -> Result<(), Error> {
        self.need_companion()?.toggle_captions().await
    }

    /// Launches an app by bundle id. Needs Companion.
    ///
    /// Sends the request `LaunchApp`, and the legacy request `_launchApp`
    /// when the device has no handler for it. `Ok` means that the device took
    /// the request, not that an app opened: tvOS 27.3 gives no error for an
    /// app that it does not have. A caller can check the bundle id with
    /// [`apps`](Self::apps) first. After the fallback, an unknown app can
    /// give a device error: tvOS 27.3 answers `_launchApp` for it with the
    /// error code 4 of `FBSOpenApplicationServiceErrorDomain`. See
    /// [`companion::Client::launch_app`].
    pub async fn launch_app(&self, bundle_id: &str) -> Result<(), Error> {
        self.need_companion()?.launch_app(bundle_id).await
    }

    /// Opens a URL. Needs Companion.
    pub async fn open_url(&self, url: &str) -> Result<(), Error> {
        self.need_companion()?.open_url(url).await
    }

    /// Installed apps. Needs Companion; not answered by all tvOS versions.
    /// `image`, `app_type` and `genre` of each [`App`] are `None`; see
    /// [`app_details`](Self::app_details) for them.
    pub async fn apps(&self) -> Result<Vec<App>, Error> {
        self.need_companion()?.apps().await
    }

    /// The app at `index` with its image, type and genre, and the number of
    /// apps of the device. Needs Companion.
    ///
    /// Sends one `FetchLaunchableApplicationsEvent` request for one app, so
    /// that the answer holds one image and stays below the largest frame
    /// that the library accepts (1 MiB).
    ///
    /// - [`AppDetails::app`] is `None` when the device has no app at `index`, which is the case for
    ///   each index from [`AppDetails::total`] on.
    /// - The index is not the place of the app in the result of [`apps`](Self::apps). The bundle id
    ///   of an index is known only from the answer.
    /// - When the app list of the device changes between two calls, an index can give another app,
    ///   so match apps by bundle id.
    /// - The icon of one known app needs a walk over the indexes until the bundle id matches, and
    ///   each step transfers one image. A caller that shows icons keeps its own map of bundle id to
    ///   image.
    ///
    /// ```no_run
    /// # async fn run(tv: ratv::AppleTv) -> Result<(), ratv::Error> {
    /// let mut index = 0;
    /// loop {
    ///     let details = tv.app_details(index).await?;
    ///     let Some(app) = details.app else { break };
    ///     if let Some(image) = &app.image {
    ///         println!("{} {} ({} bytes)", app.bundle_id, app.name, image.len());
    ///     }
    ///     index += 1;
    ///     if index >= details.total {
    ///         break;
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// A device that answers without `AppInfos`, as for [`apps`](Self::apps),
    /// gives a Companion error that names `AppInfos`; `apps` still works
    /// then. An answer above the frame limit closes the Companion
    /// connection: the call fails with [`Error::Disconnected`], and
    /// [`closed`](Self::closed) gives an error where
    /// [`Error::is_too_large`] is true. See
    /// [`companion::Client::app_details`].
    pub async fn app_details(&self, index: u32) -> Result<AppDetails, Error> {
        self.need_companion()?.app_details(index).await
    }

    /// User accounts that can be switched to. Needs Companion.
    pub async fn accounts(&self) -> Result<Vec<Account>, Error> {
        self.need_companion()?.accounts().await
    }

    /// Switches to the user account with `id`. Needs Companion.
    pub async fn switch_account(&self, id: &str) -> Result<(), Error> {
        self.need_companion()?.switch_account(id).await
    }

    /// Swipes from `from` to `to` in about `duration`. Coordinates range from 0.0 to 1.0.
    /// Each sent point is limited to this range, and NaN is sent as 0.0.
    /// The finger moves every 16 ms and rests 16 ms at `to` before its
    /// release, so it is still when it lifts.
    /// Needs Companion.
    /// The device does not answer, so `Ok` only means that the touch events were queued.
    pub async fn swipe(
        &self,
        from: (f64, f64),
        to: (f64, f64),
        duration: Duration,
    ) -> Result<(), Error> {
        self.paused.end();
        self.need_companion()?.swipe(from, to, duration).await
    }

    /// Swipes toward `direction` as the iPhone remote does: in strokes that
    /// each start at the start point of the direction.
    /// Needs Companion, for every distance: without it the call fails with
    /// [`Error::NotConnected`], also for a distance that sends nothing.
    /// The device does not answer, so `Ok` only means that the touch events were queued.
    ///
    /// - Start points: (0.2, 0.5) for right, (0.8, 0.5) for left, (0.5, 0.2) for down and (0.5,
    ///   0.8) for up. On the touch area of 1000 by 1000 units, each is 800 units from the edge that
    ///   the finger moves to.
    /// - `distance` is in touch areas: 1.0 is the full width or height. It is limited to 0.0 to
    ///   8.0, and NaN counts as 0.0. A distance below 0.001 sends nothing and returns `Ok`.
    /// - Strokes: a stroke is a press at the start point, its moves, and a release at the point of
    ///   the last move. Each stroke covers the 800 units to the edge, and the last stroke covers
    ///   the rest. So a distance of 8.0 is 10 strokes.
    /// - Moves: one per 16 ms of `duration`, and at least one per stroke. The first move of a
    ///   stroke comes 16 ms after its press, and each later move 16 ms after the move before it.
    /// - The release has no rest: it follows the last move of the stroke with no wait, and the
    ///   press of the next stroke follows it with no wait. [`swipe`](Self::swipe) rests 16 ms
    ///   before its release.
    /// - The call takes the number of moves times 16 ms. This is longer than `duration` when
    ///   `duration` has fewer 16 ms steps than the swipe has strokes.
    /// - Two touch calls at the same time (`swipe`, `swipe_direction`,
    ///   [`companion::Client::touch`]), also on clones, mix their events: the connection has one
    ///   finger.
    ///
    /// ```no_run
    /// # async fn run(tv: ratv::AppleTv) -> Result<(), ratv::Error> {
    /// use std::time::Duration;
    ///
    /// use ratv::SwipeDirection;
    ///
    /// // One stroke to the left, over 0.6 of the touch area.
    /// tv.swipe_direction(SwipeDirection::Left, 0.6, Duration::from_millis(200))
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn swipe_direction(
        &self,
        direction: SwipeDirection,
        distance: f64,
        duration: Duration,
    ) -> Result<(), Error> {
        self.paused.end();
        self.need_companion()?
            .swipe_direction(direction, distance, duration)
            .await
    }

    /// Presses Select over Companion, as a tap on the touch area of the
    /// iPhone remote does: a Select key down and up. Sends no touch event.
    /// Needs Companion. It does not fall back to MRP: use
    /// [`press`](Self::press) with `Key::Select` for that.
    /// `Ok` means that the device answered both key events. The result and
    /// the errors are the ones of
    /// [`companion::Client::press`](crate::companion::Client::press).
    ///
    /// For a touch at a point, use two [`companion::Client::touch`] calls:
    /// [`TouchPhase::Began`](companion::TouchPhase::Began), then
    /// [`TouchPhase::Ended`](companion::TouchPhase::Ended).
    ///
    /// ```no_run
    /// # async fn run(tv: ratv::AppleTv) -> Result<(), ratv::Error> {
    /// use ratv::companion::TouchPhase;
    ///
    /// // Select down and up.
    /// tv.tap().await?;
    ///
    /// // A touch at the center of the touch area.
    /// if let Some(client) = tv.companion() {
    ///     client.touch(0.5, 0.5, TouchPhase::Began).await?;
    ///     client.touch(0.5, 0.5, TouchPhase::Ended).await?;
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn tap(&self) -> Result<(), Error> {
        self.paused.end();
        self.need_companion()?.tap().await
    }

    /// The whole text of the focused text field: the text before the
    /// cursor, followed by the text after it. `None` if no text field has
    /// focus. Needs Companion.
    ///
    /// This is the text that the device reports. On tvOS 27.3, the Search
    /// screen of the TV app sometimes reported old text right after the
    /// screen was opened, while the screen showed other text.
    ///
    /// The library keeps the text field from what the device sends, so
    /// this sends no request. The text calls can run at the same time.
    /// The wait for a text session that is not started and the errors are
    /// the ones of
    /// [`companion::Client::text`](crate::companion::Client::text).
    ///
    /// ```no_run
    /// # async fn run(tv: ratv::AppleTv) -> Result<(), ratv::Error> {
    /// use ratv::companion::Event;
    ///
    /// let mut events = tv.companion().expect("Companion").events();
    /// if let Some(field) = tv.text_field().await? {
    ///     println!("{} bytes before the cursor", field.text_before.len());
    ///     // One character before the cursor.
    ///     tv.delete_text(1).await?;
    ///     tv.set_text("new text").await?;
    /// }
    /// while let Ok(event) = events.recv().await {
    ///     if event == Event::TextInputChanged {
    ///         // Sends no request.
    ///         let _text = tv.text().await?;
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub async fn text(&self) -> Result<Option<String>, Error> {
        self.need_companion()?.text().await
    }

    /// The focused text field: the text before and after the cursor, the
    /// title and the secure flag. `None` if no text field has focus. Needs
    /// Companion. Sends no request, and waits and fails as
    /// [`text`](Self::text) does.
    pub async fn text_field(&self) -> Result<Option<TextField>, Error> {
        self.need_companion()?.text_field().await
    }

    /// Replaces the text of the focused text field: deletes the text that
    /// the library keeps for the field and inserts `text`. Needs Companion.
    /// `Ok` means that the change was queued; the device does not answer
    /// it.
    ///
    /// Fails with [`Error::NoTextField`] if no text field has focus, and
    /// else as [`text`](Self::text) does. If the change cannot be queued,
    /// for example with text that is too large ([`Error::is_too_large`])
    /// or with a full outbox ([`Error::QueueFull`]), nothing is sent and
    /// the old text stays.
    pub async fn set_text(&self, text: &str) -> Result<(), Error> {
        self.need_companion()?.set_text(text).await
    }

    /// Adds text at the cursor of the focused text field. Needs Companion.
    /// `Ok` means that the change was queued.
    ///
    /// Fails with [`Error::NoTextField`] if no text field has focus, and
    /// else as [`set_text`](Self::set_text) does. Fails with an error
    /// where [`Error::is_too_large`] is true, and sends nothing, when the
    /// text of the field would be larger than the largest Companion
    /// message.
    pub async fn append_text(&self, text: &str) -> Result<(), Error> {
        self.need_companion()?.append_text(text).await
    }

    /// Removes all text of the focused text field: deletes the text that
    /// the library keeps for the field. Needs Companion. `Ok` means that
    /// the change was queued.
    ///
    /// Fails with [`Error::NoTextField`] if no text field has focus, and
    /// else as [`set_text`](Self::set_text) does.
    pub async fn clear_text(&self) -> Result<(), Error> {
        self.need_companion()?.clear_text().await
    }

    /// Deletes `count` characters before the cursor of the focused text
    /// field. Needs Companion. A character is one grapheme cluster
    /// (Unicode UAX #29), what a user sees as one character, as the Apple
    /// TV counts it. A count above the number of characters before the
    /// cursor deletes all of them. Text after the cursor stays. `Ok` means
    /// that the change was queued.
    ///
    /// In some tvOS fields (seen in the password dialog of Settings on tvOS
    /// 27.3), a delete of an emoji or of a combined character removes only
    /// a part of it. The text that the library keeps then differs from the
    /// field. Plain letters and digits are not affected.
    ///
    /// Fails with [`Error::NoTextField`] if no text field has focus, and
    /// else as [`set_text`](Self::set_text) does.
    pub async fn delete_text(&self, count: u32) -> Result<(), Error> {
        self.need_companion()?.delete_text(count).await
    }

    /// Closes all connections. When the device does not read, this can take
    /// as long as the slower client close, see
    /// [`companion::Client::close`](crate::companion::Client::close) and
    /// [`mrp::Client::close`](crate::mrp::Client::close).
    pub async fn close(&self) -> Result<(), Error> {
        let (a, b) = tokio::join!(
            async {
                match &self.companion {
                    Some(c) => c.close().await,
                    None => Ok(()),
                }
            },
            async {
                match &self.mrp {
                    Some(m) => m.close().await,
                    None => Ok(()),
                }
            }
        );
        a.and(b)
    }

    /// True if Siri is on in the device settings. Only Companion sends this.
    /// `None` without an open Companion connection or if the device does not
    /// say. [`start_siri`](Self::start_siri) can still use MRP.
    #[must_use]
    pub fn siri_enabled(&self) -> Option<bool> {
        self.open_companion()?.siri_enabled()
    }

    /// True if the Guide button does something on the current screen. Only
    /// Companion sends this. `None` without an open Companion connection or if
    /// the device did not say.
    #[must_use]
    pub fn guide_supported(&self) -> Option<bool> {
        self.open_companion()?.guide_supported()
    }

    /// Media controls that the now playing app supports, see
    /// [`companion::Client::media_controls`]. Only Companion sends this.
    /// `None` without an open Companion connection or if the device did not
    /// say. On a device that uses the legacy media control form, the first
    /// flags can come after the connect, as a
    /// [`companion::Event::MediaControl`], so this can be `None` right after
    /// the connect.
    #[must_use]
    pub fn media_controls(&self) -> Option<MediaControlFlags> {
        self.open_companion()?.media_controls()
    }

    /// True until one of the connected protocols closes.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.companion
            .as_ref()
            .is_none_or(companion::Client::is_connected)
            && self.mrp.as_ref().is_none_or(mrp::Client::is_connected)
    }

    /// Asks each protocol of this handle for now playing again, and Companion
    /// also for the media control flags, see [`companion::Client::refresh`] and
    /// [`mrp::Client::refresh`]. Use it to check that the connections still
    /// work, for example after the host was asleep.
    /// [`now_playing`](Self::now_playing) gets the answers shortly after. For
    /// [`media_controls`](Self::media_controls), see
    /// [`companion::Client::refresh`].
    /// The answer to the Companion now playing fetch of this call alone does
    /// not make [`now_playing_known`](Self::now_playing_known) true. A now
    /// playing event that can be read does, also one that the device sends
    /// for this fetch. With open MRP, see
    /// [`now_playing_known`](Self::now_playing_known): the first value that
    /// MRP sent counts, not the answer to this call.
    /// An error answer from the device counts as success. A protocol that did
    /// not connect is not asked.
    /// Companion may ask for the power state and not for now playing, or
    /// wait for no answer, see [`companion::Client::refresh`] and
    /// [`companion::Client::refresh_checks_connection`].
    ///
    /// The values are what the device reports. They do not show whether the
    /// Home Screen is in front, see [`companion::Client::media_controls`] and
    /// [`mrp::Client::refresh`].
    ///
    /// Fails if a protocol fails, for example with [`Error::Closed`] for a
    /// protocol that has closed. The other protocol is still asked. If both
    /// fail, returns the Companion error. Use [`is_open`](Self::is_open) to
    /// find a closed protocol. After another error, for example
    /// [`Error::NoAnswer`], both protocols can still be open; see
    /// [`Error::is_transient`].
    pub async fn refresh(&self) -> Result<(), Error> {
        let (a, b) = tokio::join!(
            async {
                match &self.companion {
                    Some(c) => c.refresh().await,
                    None => Ok(()),
                }
            },
            async {
                match &self.mrp {
                    Some(m) => m.refresh().await,
                    None => Ok(()),
                }
            }
        );
        a.and(b)
    }

    /// Waits until one of the connected protocols closes. Returns the error
    /// that closed it, or `None` after [`close`](Self::close). After `close`,
    /// a write error or [`Error::NoAnswer`] can still be returned when the
    /// device did not read, [`Error::Disconnected`] when the device closed
    /// the connection first, or the error of a protocol that closed before
    /// `close`. Returns at once when a protocol is already closed.
    ///
    /// The other protocol stays connected. To get all protocols back, call
    /// [`connect_missing`](Self::connect_missing), or call
    /// [`close`](Self::close) or drop all clones, then connect again. If
    /// `connect_missing` fails, this handle still has the closed protocol, so
    /// wait before trying again.
    pub async fn closed(&self) -> Option<Arc<Error>> {
        closed_of(self.companion.as_ref(), self.mrp.as_ref())
            .await
            .1
    }

    /// Waits until one of the protocols that are open now closes, see
    /// [`is_open`](Self::is_open). Returns the protocol and its reason, as
    /// [`closed`](Self::closed) does. A protocol that closed before the call
    /// is not waited on. Returns `None` at once if no protocol is open.
    pub async fn closed_protocol(&self) -> Option<(Protocol, Option<Arc<Error>>)> {
        let (companion, mrp) = (self.open_companion(), self.open_mrp());
        if companion.is_none() && mrp.is_none() {
            return None;
        }
        Some(closed_of(companion, mrp).await)
    }
}

/// Waits until one of the given clients closes. Never returns without a client.
async fn closed_of(
    companion: Option<&companion::Client>,
    mrp: Option<&mrp::Client>,
) -> (Protocol, Option<Arc<Error>>) {
    let companion = async {
        match companion {
            Some(c) => c.closed().await,
            None => std::future::pending().await,
        }
    };
    let mrp = async {
        match mrp {
            Some(m) => m.closed().await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        reason = companion => (Protocol::Companion, reason),
        reason = mrp => (Protocol::Mrp, reason),
    }
}

/// Connects the protocols that are wanted and have an endpoint, in parallel.
async fn connect_clients(
    endpoints: &Endpoints,
    credentials: &Credentials,
    options: &ClientOptions,
    want_companion: bool,
    want_mrp: bool,
) -> (
    Option<Result<companion::Client, Error>>,
    Option<Result<mrp::Client, Error>>,
) {
    let companion = async {
        match endpoints.companion.filter(|_| want_companion) {
            Some(addr) => Some(companion::Client::connect(addr, credentials, options).await),
            None => None,
        }
    };
    let mrp = async {
        match endpoints.airplay.filter(|_| want_mrp) {
            Some(addr) => Some(mrp::Client::connect(addr, credentials, options).await),
            None => None,
        }
    };
    tokio::join!(companion, mrp)
}

/// The Companion error, else the MRP error, else [`Error::NoEndpoints`].
fn first_error(companion: Option<Arc<Error>>, mrp: Option<Arc<Error>>) -> Error {
    companion
        .or(mrp)
        .and_then(Arc::into_inner)
        .unwrap_or(Error::NoEndpoints)
}

/// Splits a connect result into the client and the error, and logs the error.
fn split<T>(
    protocol: Protocol,
    result: Option<Result<T, Error>>,
) -> (Option<T>, Option<Arc<Error>>) {
    match result {
        Some(Ok(client)) => (Some(client), None),
        Some(Err(err)) => {
            tracing::debug!(%err, %protocol, "connection failed");
            (None, Some(Arc::new(err)))
        }
        None => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_are_kept_per_direction_until_taken() {
        let scrubs = Scrubs::default();
        scrubs.set(true, Scrubs::STARTED);
        scrubs.set(false, Scrubs::SKIPPED);
        assert_eq!(scrubs.take(true), Scrubs::STARTED);
        assert_eq!(scrubs.take(true), Scrubs::UNKNOWN);
        assert_eq!(scrubs.take(false), Scrubs::SKIPPED);
    }

    #[test]
    fn key_mapping() {
        // Companion command and MRP button of every key.
        let keys = [
            (Key::Up, Some(HidCommand::Up), Some(Button::Up)),
            (Key::Down, Some(HidCommand::Down), Some(Button::Down)),
            (Key::Left, Some(HidCommand::Left), Some(Button::Left)),
            (Key::Right, Some(HidCommand::Right), Some(Button::Right)),
            (Key::Select, Some(HidCommand::Select), Some(Button::Select)),
            (Key::Menu, Some(HidCommand::Menu), Some(Button::Menu)),
            (Key::Home, Some(HidCommand::Home), Some(Button::Home)),
            (Key::TopMenu, None, Some(Button::TopMenu)),
            (
                Key::PlayPause,
                Some(HidCommand::PlayPause),
                Some(Button::PlayPause),
            ),
            (
                Key::VolumeUp,
                Some(HidCommand::VolumeUp),
                Some(Button::VolumeUp),
            ),
            (
                Key::VolumeDown,
                Some(HidCommand::VolumeDown),
                Some(Button::VolumeDown),
            ),
            (Key::Sleep, Some(HidCommand::Sleep), Some(Button::Suspend)),
            (Key::Wake, Some(HidCommand::Wake), Some(Button::Wakeup)),
            (Key::Guide, Some(HidCommand::Guide), None),
            (Key::PageUp, Some(HidCommand::PageUp), None),
            (Key::PageDown, Some(HidCommand::PageDown), None),
            (Key::Mute, Some(HidCommand::Mute), Some(Button::Mute)),
            (Key::Power, Some(HidCommand::Power), None),
            (Key::Screensaver, Some(HidCommand::Screensaver), None),
            (Key::Siri, Some(HidCommand::Siri), Some(Button::Siri)),
        ];
        for (key, hid, button) in keys {
            assert_eq!(key.hid(), hid, "{key:?}");
            assert_eq!(key.button(), button, "{key:?}");
        }
        // The codes of the page, mute and power keys.
        let code = |key: Key| key.hid().map(|c| c as u8);
        assert_eq!(code(Key::PageUp), Some(15));
        assert_eq!(code(Key::PageDown), Some(16));
        assert_eq!(code(Key::Mute), Some(18));
        assert_eq!(code(Key::Power), Some(19));
    }

    #[test]
    fn support() {
        let mut np = NowPlaying::default();
        assert_eq!(Support::of(&np, Command::Play), Support::Unknown);
        np.commands = vec![Command::Pause];
        assert_eq!(Support::of(&np, Command::Pause), Support::Yes);
        assert_eq!(Support::of(&np, Command::Play), Support::No);
    }

    #[tokio::test]
    async fn no_endpoints() {
        let err = AppleTv::connect(
            &Endpoints::default(),
            &test_credentials(),
            &ClientOptions::default(),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, Error::NoEndpoints));
    }

    #[tokio::test]
    async fn pair_needs_endpoints() {
        let err = pair(&Endpoints::default(), &PairOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err, Error::NoEndpoints));
    }

    fn test_credentials() -> Credentials {
        Credentials::new([0; 32], [0; 32].into(), Vec::new(), Vec::new())
    }
}
