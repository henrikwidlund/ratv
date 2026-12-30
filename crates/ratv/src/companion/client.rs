use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use bytes::Bytes;
use ratv_companion::message::{
    self, Account, App, AppDetails, AttentionState, ButtonState, CaptionSetting, Event,
    FetchAccounts, FetchAppDetails, FetchApps, FetchAttentionState, FetchMediaControlStatus,
    FetchSiriStatus, FetchSupportedActions, Hid, HidClick, HidCommand, Interest, LaunchApp,
    LaunchAppById, MediaControl, MediaControlCommand, MediaControlFlags, Message, MessageType,
    NoHandlerReply, Outgoing, SessionStart, SessionStop, SiriStop, SwitchAccount, SystemInfo,
    TextInputStart, TextInputStop, ToggleCaptions, Touch, TouchPhase, TouchStart, TouchStop,
    TvRemoteSessionStart, TvRemoteSessionStop, event,
};
use ratv_companion::now_playing::{FetchNowPlaying, NowPlaying};
use ratv_companion::text_input::{self, TextEdit, TextInputCommand, TextPayload};
use ratv_companion::{Connection, FrameType};
use ratv_hap::{Credentials, SharedSecret, pair_verify};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::sync::{Notify, broadcast, oneshot, watch};
use tracing::{Instrument, Span};
use unicode_segmentation::UnicodeSegmentation;

use super::io::{Step, flush, pairing_step};
use crate::ClientOptions;
use crate::link::{self, Batches, CloseGuard, Link, LinkTx, Queued};
use crate::tcp::READ_CHUNK;
use crate::touch::{self, SwipeDirection};
use crate::{Argument, Error, log, mac, rng, tcp};

const EVENT_CAPACITY: usize = 32;
/// Error code of the answer to a request that the device has no handler for.
const NO_HANDLER: i64 = 58_822;
/// Value of `Shared::now_playing_known`: no now playing data from the device yet.
const NP_UNKNOWN: u8 = 0;
/// Value of `Shared::now_playing_known`: data from the device.
const NP_KNOWN: u8 = 1;
/// Value of `Shared::now_playing_known`: a now playing event came that could
/// not be read. A later fetch answer then does not make the value known.
const NP_UNREADABLE: u8 = 2;
/// Value of `Shared::refresh_probe`: [`Client::refresh`] waits for the answer
/// to the now playing fetch.
const PROBE_NOW_PLAYING: u8 = 0;
/// Value of `Shared::refresh_probe`: the device did not answer the now
/// playing fetch of the connect, so [`Client::refresh`] waits for the answer
/// to the power state fetch.
const PROBE_POWER: u8 = 1;
/// Value of `Shared::refresh_probe`: the device answered neither fetch of the
/// connect, so [`Client::refresh`] waits for no answer.
const PROBE_NONE: u8 = 2;
/// Time for the clean close of the stream when the connection ends or
/// pair-verify fails ([`tcp::close_gracefully`]). A stream from
/// [`Client::connect_stream`] could otherwise keep the task alive while a
/// client exists.
const SHUTDOWN_TIMEOUT: Duration = link::CLOSE_LIMIT;

/// tvOS 27 ignores a Wake that comes less than about 5 s after the device
/// starts to sleep (measured: 4 s fails, 5 s works). Some margin is added.
const WAKE_AFTER_SLEEP: Duration = Duration::from_secs(6);
/// Time after a Wake of `turn_on` until Wake is pressed again when the device
/// still reads asleep. On tvOS 27.3 the awake state came 5.4 s to 8.9 s after
/// a Wake that worked, and 19.3 s one time.
const WAKE_AGAIN_AFTER: Duration = Duration::from_secs(10);
/// Most Wake presses that follow the Wake of one `turn_on`.
const WAKE_AGAIN_MAX: u32 = 3;
/// Encoded messages that are not sent yet. Checked before each push, so the
/// outbox can be larger than this by one message. These skip it: the button
/// releases of `press` (also the screensaver key up, and `tap`, which is a
/// key press of Select), `hold` and `ButtonHold`, the finger lifts at the
/// end of `swipe` and of each stroke of `swipe_direction`, the releases
/// from the drop guards of these and of `double_tap`, the Siri stop, the answer to
/// `_siriEndpoint`, and the close messages of `close` and of the drop of the
/// last clone (at most 12, three of them the `_interest` events that remove
/// the registrations of [`TEXT_EVENTS`], see [`Inner::queue_stops`]).
/// Releases sent with
/// the public `button` and `touch`, also the ones `double_tap` sends, do
/// not. The answer to another request of the device does not either: it is
/// dropped when the outbox is full.
const MAX_OUTBOX: usize = 1 << 20;
/// Longest wait of `close` for the answers to the close requests before
/// `_sessionStop`, as the iPhone remote of iOS 27.3.1 waits.
const STOP_WAIT: Duration = Duration::from_secs(2);
/// Registrations that the close removes, in the order of the iPhone remote
/// of iOS 27.3.1. It removes none for `TVSystemStatus`, and the library none
/// for `SystemStatus`. In the legacy media control form the close removes
/// `_iMC` right after these, see [`Inner::queue_stops`].
const DEREGISTERED: [&str; 4] = [
    event::SUPPORTED_ACTIONS,
    event::NOW_PLAYING_INFO,
    event::SIRI_STATUS,
    event::MEDIA_CONTROL_STATUS,
];
/// Text events that the connect registers right before its `_tiStart` and
/// that the close removes after [`DEREGISTERED`], in this order, as the
/// iPhone remote of iOS 27.3.1 registers them for its text session.
const TEXT_EVENTS: [&str; 3] = [
    event::TEXT_INPUT_STARTED,
    event::TEXT_INPUT_STOPPED,
    event::TEXT_INPUT_CHANGED,
];

/// Own session id of the next connect, see [`take_id`]. One counter for the
/// process, as rapportd of tvOS 27.3.1 keeps one as a client.
static SESSION_IDS: AtomicU32 = AtomicU32::new(1);

/// High half of each `sourceRevision`, see [`revision_epoch`].
static REVISION_EPOCH: OnceLock<u32> = OnceLock::new();

/// Low half of the last `sourceRevision`. One counter for the process, as
/// `RemoteTextInput` of iOS 27.3.1 keeps one.
static REVISIONS: AtomicU32 = AtomicU32::new(0);

/// The high half of each `sourceRevision` of the process: 32 random bits
/// that are not 0, set on the first call, as `RemoteTextInput` of iOS 27.3.1
/// sets them.
fn revision_epoch() -> u32 {
    *REVISION_EPOCH.get_or_init(|| {
        loop {
            let epoch = rng::u32();
            if epoch != 0 {
                break epoch;
            }
        }
    })
}

/// The next `sourceRevision`: adds 1 to `counter`, with a wrap to 0 after
/// `u32::MAX`, and joins `epoch` as the high half with the new count as the
/// low half. The bits are kept, so an `epoch` with the top bit set gives a
/// negative value.
fn next_revision(epoch: u32, counter: &AtomicU32) -> i64 {
    let count = counter.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    ((u64::from(epoch) << 32) | u64::from(count)).cast_signed()
}

/// Removes the last `count` grapheme clusters of `text`, or all of them
/// when there are fewer. A grapheme cluster is an extended grapheme cluster
/// of Unicode UAX #29, which the Apple TV counts in `deletionCount`.
fn remove_last_graphemes(text: &mut String, count: u32) {
    let count = usize::try_from(count).unwrap_or(usize::MAX);
    let kept = text
        .grapheme_indices(true)
        .rev()
        .take(count)
        .last()
        .map_or(text.len(), |(at, _)| at);
    text.truncate(kept);
}

/// Checks the bound of the kept text: `kept` bytes with `added` more must
/// not be more than `limit`. Else the error has the length that the text
/// would have.
fn check_kept_len(kept: usize, added: usize, limit: usize) -> Result<(), Error> {
    let len = kept.saturating_add(added);
    if len > limit {
        return Err(ratv_companion::Error::FrameTooLarge(len).into());
    }
    Ok(())
}

/// The step of [`Client::queue_text_change`] on the kept state `kept`.
/// `limit` is the bound of the kept text in bytes, and `queue` queues the
/// `_tiC` event. Over the bound, or when `queue` fails, nothing more is
/// done: `kept` stays as it is.
fn change_kept_text(
    kept: &mut Kept,
    change: TextChange<'_>,
    limit: usize,
    queue: impl FnOnce(&TextInputCommand<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    let kept = kept.field()?.ok_or(Error::NoTextField)?;
    let Some((delete, insert)) = change.planned(&kept.field) else {
        return Ok(());
    };
    if let TextChange::Append(text) = change {
        let field = &kept.field;
        let len = field.text_before.len() + field.text_after.len();
        check_kept_len(len, text.len(), limit)?;
    }
    // Taken under the lock, so the values are in the order of the events.
    let revision = next_revision(revision_epoch(), &REVISIONS);
    let edit = TextEdit {
        delete,
        insert,
        revision,
    };
    let data = text_input::edit_text(&kept.uuid, &edit);
    queue(&TextInputCommand { data: &data })?;
    change.apply(&mut kept.field);
    Ok(())
}

/// The focused text field of the device, from
/// [`Client::text_field`].
///
/// `Debug` shows the lengths of the texts and of the title, not their
/// content.
///
/// Only the library makes a value. Code outside the crate cannot build
/// one with a struct literal:
///
/// ```compile_fail,E0639
/// let _field = ratv::TextField {
///     text_before: String::new(),
///     text_after: String::new(),
///     title: None,
///     secure: None,
/// };
/// ```
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextField {
    /// Text before the cursor.
    pub text_before: String,
    /// Text after the cursor.
    pub text_after: String,
    /// Prompt of the field, else its title. `None` if the device sent
    /// neither.
    pub title: Option<String>,
    /// True for a password field. `None` if the device does not say.
    pub secure: Option<bool>,
}

/// Shows lengths only: the texts and the title are text input.
impl std::fmt::Debug for TextField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextField")
            .field("text_before_len", &self.text_before.len())
            .field("text_after_len", &self.text_after.len())
            .field("title_len", &self.title.as_deref().map(str::len))
            .field("secure", &self.secure)
            .finish()
    }
}

/// Text session of a connection.
#[derive(Debug, Default, Clone, Copy)]
enum TextSession {
    /// No `_tiStart` was queued, or the last one failed.
    #[default]
    NotStarted,
    /// A `_tiStart` is queued and has no result yet.
    Waiting(TextStartWait),
    /// A `_tiStart` was answered in time without an error. Stays until the
    /// connection closes.
    Started,
}

/// A `_tiStart` that has no result yet.
#[derive(Debug, Clone, Copy)]
struct TextStartWait {
    /// End of the wait for the answer.
    deadline: tokio::time::Instant,
    xid: u32,
    /// Place of the request in the outbox.
    queued: Queued,
    /// Number of this `_tiStart`, see [`TextState::generation`].
    generation: u64,
    /// True for the `_tiStart` of the connect, which stays in the outbox
    /// at its deadline.
    connect: bool,
}

/// Why a `_tiStart` did not start the text session.
#[derive(Debug, Clone)]
enum TextStartError {
    /// The error answer of the device.
    Device(ratv_companion::Error),
    /// No answer at the deadline.
    NoAnswer,
    /// The request was still in the outbox at the deadline and was removed.
    SendTimeout,
}

impl From<TextStartError> for Error {
    fn from(err: TextStartError) -> Self {
        let id = <TextInputStart as Outgoing>::ID;
        match err {
            TextStartError::Device(err) => err.into(),
            TextStartError::NoAnswer => Self::NoAnswer(id),
            TextStartError::SendTimeout => Self::SendTimeout(id),
        }
    }
}

/// Text field that the library keeps, with the session UUID that its text
/// operations name.
struct KeptField {
    field: TextField,
    uuid: [u8; 16],
}

impl KeptField {
    /// The field of a payload with the session UUID `uuid`, from the
    /// payload alone: a missing text is empty, a missing title or secure
    /// flag is `None`.
    fn new(uuid: [u8; 16], payload: TextPayload) -> Self {
        let (text_before, text_after) = payload
            .document
            .map_or_default(|document| (document.before, document.after));
        let (title, secure) = payload
            .traits
            .map_or_default(|traits| (traits.title, traits.secure));
        Self {
            field: TextField {
                text_before,
                text_after,
                title,
                secure,
            },
            uuid,
        }
    }
}

/// What the library knows of the focused text field of the device.
#[derive(Default)]
enum Kept {
    /// No text field has focus.
    #[default]
    None,
    /// The focused text field.
    Field(KeptField),
    /// The last payload could not be read. Holds the name of the field
    /// that failed.
    Unreadable(&'static str),
}

/// Result of `text_input::payload` for a message of the device.
type PayloadRead = Result<Option<TextPayload>, ratv_companion::Error>;

impl Kept {
    /// The state after a `_tiStart` answer or a `_tiStarted` event with the
    /// payload `read`: a new field, from the payload alone.
    fn started(read: PayloadRead) -> Self {
        match read {
            Ok(None) => Self::None,
            Ok(Some(payload)) => match (payload.version, payload.uuid) {
                (Some(version), _) if version != 1 => {
                    tracing::debug!(version, "text payload not used");
                    Self::None
                }
                (_, Some(uuid)) => Self::Field(KeptField::new(uuid, payload)),
                (_, None) => Self::unreadable("sessionUUID"),
            },
            Err(err) => Self::unreadable(failed_field(&err)),
        }
    }

    /// Applies the payload `read` of a `_tiC` event of the device. Each
    /// part of the payload replaces the kept part. Without a kept field, a
    /// payload with a session UUID gives a new field, and one without
    /// changes nothing.
    fn changed(&mut self, read: PayloadRead) {
        let payload = match read {
            Ok(Some(payload)) => payload,
            Ok(None) => return,
            Err(err) => {
                *self = Self::unreadable(failed_field(&err));
                return;
            }
        };
        if let Some(version) = payload.version
            && version != 1
        {
            tracing::debug!(version, "text payload not used");
            return;
        }
        let Self::Field(kept) = self else {
            if let Some(uuid) = payload.uuid {
                *self = Self::Field(KeptField::new(uuid, payload));
            } else {
                tracing::debug!("text payload not used: no kept field");
            }
            return;
        };
        if let Some(uuid) = payload.uuid {
            kept.uuid = uuid;
        }
        if let Some(document) = payload.document {
            kept.field.text_before = document.before;
            kept.field.text_after = document.after;
        }
        if let Some(traits) = payload.traits {
            kept.field.title = traits.title;
            kept.field.secure = traits.secure;
        }
    }

    /// The state for a payload whose field `name` could not be read.
    fn unreadable(name: &'static str) -> Self {
        tracing::debug!(field = name, "text payload not read");
        Self::Unreadable(name)
    }

    /// The kept field, `None` without one. Fails while the last payload
    /// could not be read.
    fn field(&mut self) -> Result<Option<&mut KeptField>, Error> {
        match self {
            Self::None => Ok(None),
            Self::Field(kept) => Ok(Some(kept)),
            Self::Unreadable(name) => Err(ratv_companion::Error::InvalidField(name).into()),
        }
    }
}

/// Name of the field that made `text_input::payload` fail with `err`.
const fn failed_field(err: &ratv_companion::Error) -> &'static str {
    match err {
        ratv_companion::Error::InvalidField(name) => name,
        _ => "_tiD",
    }
}

/// One change of the focused text field by a text call.
#[derive(Clone, Copy)]
enum TextChange<'a> {
    /// Adds the text at the cursor.
    Append(&'a str),
    /// Replaces all text.
    Set(&'a str),
    /// Removes all text.
    Clear,
    /// Deletes this many grapheme clusters before the cursor.
    Delete(u32),
}

impl<'a> TextChange<'a> {
    /// `deletionCount` and `insertionText` of the `_tiC` event that makes
    /// this change to `field`. `None` when there is nothing to send: no
    /// count and no text.
    ///
    /// `Set` and `Clear` count the text before and after the cursor in
    /// UTF-16 code units, as the iPhone remote of iOS 27.3.1 sends the
    /// length of the text. The Apple TV (tvOS 27.3) counts grapheme
    /// clusters and deletes all text before the cursor for a count above
    /// their number, so this count is never too small.
    fn planned(self, field: &TextField) -> Option<(u32, &'a str)> {
        let all = || {
            let units = |text: &str| text.encode_utf16().count();
            let count = units(&field.text_before) + units(&field.text_after);
            u32::try_from(count).unwrap_or(u32::MAX)
        };
        let (delete, insert) = match self {
            Self::Append(text) => (0, text),
            Self::Set(text) => (all(), text),
            Self::Clear => (all(), ""),
            Self::Delete(_) if field.text_before.is_empty() => (0, ""),
            Self::Delete(count) => (count, ""),
        };
        (delete != 0 || !insert.is_empty()).then_some((delete, insert))
    }

    /// Makes this change to the kept `field`, as the device makes it.
    fn apply(self, field: &mut TextField) {
        match self {
            Self::Append(text) => field.text_before.push_str(text),
            Self::Set(text) => {
                field.text_before.clear();
                field.text_before.push_str(text);
                field.text_after.clear();
            }
            Self::Clear => {
                field.text_before.clear();
                field.text_after.clear();
            }
            Self::Delete(count) => remove_last_graphemes(&mut field.text_before, count),
        }
    }
}

/// Text session and kept text field of a connection. Dropped when the
/// background task ends: the field can hold a password.
#[derive(Default)]
struct TextState {
    session: TextSession,
    /// Number of the newest `_tiStart`. Grows by 1 with each one.
    generation: u64,
    /// Number and result of the last `_tiStart` that finished.
    finished: Option<(u64, Result<(), TextStartError>)>,
    kept: Kept,
    /// Set when the background task ends.
    closed: bool,
}

/// Shows only whether a field is kept: the state is text input.
impl std::fmt::Debug for TextState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextState")
            .field("field", &matches!(self.kept, Kept::Field(_)))
            .finish_non_exhaustive()
    }
}

/// `id`, or 1 for 0: the transaction id and the session id skip 0.
const fn nonzero_id(id: u32) -> u32 {
    if id == 0 { 1 } else { id }
}

/// The id after `id`: adds 1, and skips 0 when the counter wraps.
const fn id_after(id: u32) -> u32 {
    nonzero_id(id.wrapping_add(1))
}

/// Takes the id that `counter` holds and stores the one after it, see
/// [`id_after`].
fn take_id(counter: &AtomicU32) -> u32 {
    counter.update(Ordering::Relaxed, Ordering::Relaxed, id_after)
}

/// Connected Companion session.
///
/// Requests can be sent from several tasks at the same time. Clones share the
/// session. A background task owns the socket; it stops when the last clone is
/// dropped, after [`close`](Self::close), when the device disconnects, or after
/// silent timeouts ([`ClientOptions::max_silent_timeouts`]). A
/// [`Siri`](super::Siri) and a [`ButtonHold`] hold a clone, so dropping the
/// other clones does not stop the connection.
///
/// When the last clone is dropped, the task stops the session and closes the
/// connection as `close` does, in the background, within 1 s, while the
/// runtime runs: it sends the same close messages in the same order,
/// with the three `_interest` events that remove the registrations of
/// `_tiStarted`, `_tiStopped` and `_tiC` when the connect queued them, and
/// `_sessionStop` last, without a wait for their answers. `close` waits for
/// the close.
#[derive(Debug, Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    shared: Arc<Shared>,
    link: Link,
    /// Owned by the task, so receivers close when it ends.
    events: broadcast::WeakSender<Event>,
    now_playing: watch::Receiver<NowPlaying>,
    xid: AtomicU32,
    timeout: Duration,
    silent: SilentTimeouts,
    /// Silent timeouts after which the connection is treated as dead. 0 means never.
    max_silent_timeouts: u32,
    /// True while a [`Siri`](super::Siri) exists.
    siri_active: AtomicBool,
    /// True after the device answered `LaunchApp` with the missing handler
    /// error. [`Client::launch_app`] then sends only `_launchApp`.
    launch_legacy: AtomicBool,
    span: Span,
}

impl Drop for Inner {
    /// Tells the task to stop the session and close the connection. The task
    /// is not aborted, so that it can close it cleanly, which takes up to
    /// [`link::CLOSE_LIMIT`]. See [`Inner::close_now`] for the close
    /// messages.
    fn drop(&mut self) {
        self.close_now(&mut self.shared.outbox());
        self.shared.wake.notify_one();
        self.shared.dropped.notify_one();
    }
}

/// A close request that [`Client::close`] waits for: its message identifier
/// and the receiver of its answer.
type StopWait = Option<(&'static str, oneshot::Receiver<Reply>)>;

impl Inner {
    /// Queues each close message that is not queued yet, `_sessionStop`
    /// last, with no wait for answers, and tells the task to close. Does
    /// nothing after the end of the task, which does not read it then.
    fn close_now(&self, out: &mut Outbox) {
        if !self.link.is_open() {
            return;
        }
        self.queue_stops(out, false);
        self.queue_session_stop(out, false);
        out.close = true;
    }

    /// Queues the close messages before `_sessionStop`, in the order of the
    /// iPhone remote of iOS 27.3.1: `TVRCSessionStop`, one `_interest` event
    /// for each of [`DEREGISTERED`], one for `_iMC` in the legacy media
    /// control form, one for each of [`TEXT_EVENTS`] when
    /// the connect queued their registration, `_tiStop` when the text
    /// session is started, and `_touchStop` when the touch id is kept. With
    /// `wait`, returns the waits for the answers of the requests. Queues
    /// them once for a connection, and not without a session.
    ///
    /// All that decides the messages is read from `out`, under its lock,
    /// so a close sees the kept state of the session whole. The media
    /// control form is the exception: it is read from
    /// [`Shared::media_form`], which is set before the `_iMC` registration
    /// is queued. The form alone decides whether `_iMC` is removed.
    fn queue_stops(&self, out: &mut Outbox, wait: bool) -> [StopWait; 3] {
        if out.stop != Stop::None || !self.has_session(out) {
            return [None, None, None];
        }
        out.stop = Stop::Requests;
        let tv_remote = self.push_stop(out, &TvRemoteSessionStop, wait);
        let text_events: &[&str] = if out.text_registered {
            &TEXT_EVENTS
        } else {
            &[]
        };
        let legacy: &[&str] = if self.shared.media_form.load(Ordering::Relaxed) == FORM_LEGACY {
            &[event::MEDIA_CONTROL]
        } else {
            &[]
        };
        for name in DEREGISTERED.iter().chain(legacy).chain(text_events) {
            let interest = Interest {
                register: &[],
                deregister: &[*name],
            };
            self.push_stop(out, &interest, false);
        }
        let text = if out.text_started {
            self.push_stop(out, &TextInputStop, wait)
        } else {
            None
        };
        let touch = out.touch_id;
        let touch = touch.and_then(|id| self.push_stop(out, &TouchStop { id }, wait));
        [tv_remote, text, touch]
    }

    /// Queues `_sessionStop` once for a connection, and not without a
    /// session. With `wait`, returns the wait for its answer.
    fn queue_session_stop(&self, out: &mut Outbox, wait: bool) -> StopWait {
        if out.stop == Stop::Session || !self.has_session(out) {
            return None;
        }
        out.stop = Stop::Session;
        let session_id = out.session_id;
        self.push_stop(out, &SessionStop { session_id }, wait)
    }

    /// True if the session started and the task still reads the outbox.
    fn has_session(&self, out: &Outbox) -> bool {
        out.session_id != 0 && self.link.is_open()
    }

    /// Pushes a close message, which skips the outbox size limit. With
    /// `wait`, returns the wait for the answer of a request.
    fn push_stop<M: Outgoing>(&self, out: &mut Outbox, msg: &M, wait: bool) -> StopWait {
        let xid = take_id(&self.xid);
        tracing::trace!(parent: &self.span, id = M::ID, xid, "close message");
        out.push(msg, xid, true).ok()?;
        if !wait {
            return None;
        }
        let (reply, rx) = oneshot::channel();
        out.pending.push((xid, reply));
        Some((M::ID, rx))
    }

    /// Waits until `deadline` for the answer to a close request and logs
    /// the result. A close request that is still in the outbox at
    /// `deadline` stays there.
    async fn stop_answered(&self, wait: StopWait, deadline: tokio::time::Instant) {
        let Some((id, rx)) = wait else {
            return;
        };
        let span = &self.span;
        match tokio::time::timeout_at(deadline, rx).await {
            Ok(Ok(Ok(_))) => tracing::trace!(parent: span, id, "response"),
            Ok(Ok(Err(err))) => tracing::debug!(parent: span, id, %err, "close request failed"),
            Ok(Err(_)) => tracing::debug!(parent: span, id, "closed before the answer"),
            Err(_) => tracing::debug!(parent: span, id, "close request timed out"),
        }
    }
}

/// Requests that timed out while the device sent nothing.
#[derive(Debug, Default)]
struct SilentTimeouts {
    /// Requests, one after the other, that timed out while nothing was
    /// received.
    count: AtomicU32,
    /// Number of counted timeouts. A request counts only if no other
    /// timeout was counted since it started, so overlapping requests count once.
    seq: AtomicU64,
}

/// Written by clients, read by the background task.
#[derive(Debug, Default)]
struct Shared {
    outbox: Mutex<Outbox>,
    wake: Notify,
    /// Notified when the last client is dropped, see [`link::run_until_dropped`].
    dropped: Notify,
    /// Number of reads with data, to see if the device sends anything.
    reads: AtomicU64,
    /// Last [`Event::ScreenChanged`], see [`to_flag`].
    guide_supported: AtomicU8,
    /// True after the [`Event::ScreenChanged`] that answers the connect fetch,
    /// or after the fetch failed. That answer is not sent to `events`.
    screen_fetch_done: AtomicBool,
    /// Siri on in the device settings, see [`to_flag`].
    siri_enabled: AtomicU8,
    /// Last [`Event::MediaControl`] flags with [`MEDIA_KNOWN`] set, or 0 if unknown.
    media_controls: AtomicU64,
    /// Media control form of the connection: [`FORM_UNSET`] until the
    /// `FetchMediaControlStatus` of the connect is answered or reaches its
    /// time limit, then [`FORM_STATUS`] or [`FORM_LEGACY`]. Set one time.
    media_form: AtomicU8,
    /// True if the device has the request `ToggleCaptions`, from the
    /// [`SystemInfo`] reply of the connect. Set one time.
    has_toggle_captions: AtomicBool,
    /// `_x` of the one `FetchMediaControlStatus` whose answer the background
    /// task reads, see [`Shared::media_fetch_answered`]. 0 when none waits;
    /// no request has the `_x` 0. A newer fetch replaces the id.
    media_fetch: AtomicU32,
    /// [`STOP_OWED`] or [`STOP_OWED_PTT`] while a [`Siri`](super::Siri) has
    /// queued `_siriStart` and no side has taken the `_siriStop` for it, else
    /// [`STOP_NOT_OWED`]. Only the side that swaps it to [`STOP_NOT_OWED`]
    /// may send `_siriStop`, so it is sent at most once for a session. A
    /// [`Siri`](super::Siri) sends none for a start that was not sent. A Menu
    /// key sends it also for a start that is not sent yet or was removed
    /// from the outbox, while the `Siri` has not read that yet.
    siri_stop_owed: AtomicU8,
    /// Number of Siri sessions that a Menu key ended, see [`Client::button`].
    siri_stops: AtomicU32,
    /// [`NP_KNOWN`] when the device answered the now playing fetch without an
    /// error or sent now playing that could be read, so an empty value means
    /// that nothing plays.
    now_playing_known: AtomicU8,
    /// Request that [`Client::refresh`] waits for, see [`PROBE_NOW_PLAYING`].
    refresh_probe: AtomicU8,
    /// When the device started to sleep: the first Sleep press or click
    /// that succeeded or asleep event after the last awake, screensaver or
    /// idle event, or Wake press or click that succeeded 6 s or more after
    /// the start. See
    /// [`Shared::clicked`]. `None` while it is awake.
    asleep_at: Mutex<Option<tokio::time::Instant>>,
    /// Changes with each `turn_on`, each Sleep press or click that
    /// succeeded, and each awake, screensaver or idle event. A change ends
    /// the Wake presses that follow an older `turn_on`, see
    /// [`wake_again`].
    wake_epoch: AtomicU32,
    /// Last power state, see [`attention_code`] and [`WOKE`].
    /// [`NO_ATTENTION`] until the device says.
    attention: AtomicU8,
    /// Text session and kept text field. Lock order: this lock first, then
    /// `outbox`. Never held across an `await`.
    text: Mutex<TextState>,
    /// Notified with `notify_waiters` when a `_tiStart` finishes and when
    /// the background task ends.
    text_changed: Notify,
}

/// Stores an `Option<bool>` in an atomic: 0 unknown, 1 false, 2 true.
const fn to_flag(v: Option<bool>) -> u8 {
    match v {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    }
}

const fn from_flag(v: u8) -> Option<bool> {
    match v {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// Value of [`Shared::siri_stop_owed`]: no `_siriStop` is owed.
const STOP_NOT_OWED: u8 = 0;
/// Value of [`Shared::siri_stop_owed`]: a `_siriStop` is owed.
const STOP_OWED: u8 = 1;
/// Value of [`Shared::siri_stop_owed`]: a `_siriStop` with
/// [`SiriStop::ptt_flags`] is owed.
const STOP_OWED_PTT: u8 = 2;

/// Value of [`Shared::attention`] before a power state event or a known
/// fetch answer.
const NO_ATTENTION: u8 = 0;
/// Value of [`Shared::attention`] from the start of a wake from the
/// screensaver by a key press, until the device sends a state or the wake
/// is given back. Reads as awake.
const WOKE: u8 = 6;

/// Stores an [`AttentionState`] from the device in an atomic. Never
/// [`NO_ATTENTION`], so an unknown state from the device is not taken for
/// "not set".
const fn attention_code(state: AttentionState) -> u8 {
    match state {
        AttentionState::Asleep => 1,
        AttentionState::Screensaver => 2,
        AttentionState::Awake => 3,
        AttentionState::Idle => 4,
        _ => 5,
    }
}

const fn attention_from(code: u8) -> AttentionState {
    match code {
        1 => AttentionState::Asleep,
        2 => AttentionState::Screensaver,
        3 | WOKE => AttentionState::Awake,
        4 => AttentionState::Idle,
        _ => AttentionState::Unknown,
    }
}

/// Bit in [`Shared::media_controls`] that marks the flags as known.
const MEDIA_KNOWN: u64 = 1 << 32;

/// Value of [`Shared::media_form`]: the form is not set. A flags event is
/// ignored, and the close removes no `_iMC` registration.
const FORM_UNSET: u8 = 0;
/// Value of [`Shared::media_form`]: the status form. Commands go as
/// `MediaControlCommand`, and the flags come from `MediaControlStatus`
/// events and from the answers to `FetchMediaControlStatus`.
const FORM_STATUS: u8 = 1;
/// Value of [`Shared::media_form`]: the legacy form. Commands go as `_mcc`,
/// and the flags come from `_iMC` events.
const FORM_LEGACY: u8 = 2;

#[derive(Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "facts about the session for the close, not a state machine"
)]
struct Outbox {
    /// OPACK payloads to send, each after its length as `u32` little endian.
    buf: Vec<u8>,
    /// Counts how often the task took the buffer, and tracks removed messages.
    batches: Batches,
    /// Requests that wait for a response, by xid.
    pending: Vec<(u32, oneshot::Sender<Reply>)>,
    /// Set by `close`, and when the last client is dropped.
    close: bool,
    /// Close messages that are queued.
    stop: Stop,
    /// Set when requests time out and nothing is received.
    stalled: bool,
    /// Combined session id. The background task keeps it when it reads a
    /// valid answer to the `_sessionStart` of the connect before the
    /// deadline of that request. 0 until then. The close sends its
    /// messages only with it.
    session_id: u64,
    /// Own session id in the `_sessionStart` of the connect.
    own_session_id: u32,
    /// The `_sessionStart` of the connect.
    session_start: StartWait,
    /// `_x` and deadline of the `_touchStart` of the connect, until the
    /// background task reads its answer.
    touch_start: Option<(u32, tokio::time::Instant)>,
    /// `_i` of the `_touchStart` answer. The background task keeps it when
    /// it reads the answer before the deadline of that request. The close
    /// sends `_touchStop` with it.
    touch_id: Option<i64>,
    /// True when the connect queued the registration of [`TEXT_EVENTS`].
    /// The close then removes them.
    text_registered: bool,
    /// `_x` of the `_tiStart` that waits for its answer, see
    /// [`TextSession::Waiting`].
    text_start: Option<u32>,
    /// True when the text session is [`TextSession::Started`]. The close
    /// then sends `_tiStop`. The background task sets it while it holds
    /// the lock of [`Shared::text`], so the close needs only this lock.
    text_started: bool,
}

/// The `_sessionStart` of the connect, as the background task sees it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum StartWait {
    /// Not queued, or answered before its deadline.
    #[default]
    None,
    /// Queued with this `_x`. The answer counts until `deadline`.
    Waiting {
        xid: u32,
        deadline: tokio::time::Instant,
    },
    /// The answer came after the deadline.
    Late,
}

/// Close messages of a connection that are queued, see [`Inner::queue_stops`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// None.
    #[default]
    None,
    /// The ones before `_sessionStop`.
    Requests,
    /// All.
    Session,
}

/// Shows lengths and flags only: the buffer can hold text input.
impl std::fmt::Debug for Outbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Outbox")
            .field("buf_len", &self.buf.len())
            .field("pending", &self.pending.len())
            .field("close", &self.close)
            .field("stop", &self.stop)
            .field("stalled", &self.stalled)
            .finish_non_exhaustive()
    }
}

/// Response payload, or the error the device sent.
type Reply = Result<Bytes, ratv_companion::Error>;

impl Outbox {
    /// Encodes `msg` with its length in front. A `release` skips the size limit.
    fn push<M: Outgoing>(&mut self, msg: &M, xid: u32, release: bool) -> Result<Queued, Error> {
        if !release && self.buf.len() > MAX_OUTBOX {
            return Err(Error::QueueFull);
        }
        let start = self.buf.len();
        self.buf.extend_from_slice(&[0; 4]);
        message::encode(msg, xid, &mut self.buf);
        let len = self.buf.len() - start - 4;
        if len > ratv_companion::MAX_MESSAGE_LEN {
            self.buf.truncate(start);
            return Err(ratv_companion::Error::FrameTooLarge(len).into());
        }
        let len = u32::try_from(len).unwrap_or(u32::MAX);
        self.buf[start..start + 4].copy_from_slice(&len.to_le_bytes());
        Ok(self.batches.queued(start, self.buf.len()))
    }

    /// Removes a message if the task has not taken it. True if removed.
    fn remove(&mut self, queued: Queued) -> bool {
        let len = self.batches.remove(queued, &mut self.buf);
        if let Some(len) = len {
            self.buf.truncate(len);
        }
        len.is_some()
    }

    /// For the response `msg` with the `_x` `xid`: takes the sender of the
    /// request that waits for it, if any, and notes the answer with
    /// [`start_answered`](Self::start_answered). Returns the sender, the
    /// error of `start_answered`, and whether `msg` answers the `_tiStart`
    /// that waits.
    fn answered(
        &mut self,
        xid: u32,
        msg: &Message<'_>,
    ) -> (
        Option<oneshot::Sender<Reply>>,
        Option<ratv_companion::Error>,
        bool,
    ) {
        let at = self.pending.iter().position(|(x, _)| *x == xid);
        let reply = at.map(|i| self.pending.swap_remove(i).1);
        let unreadable = self.start_answered(xid, msg);
        (reply, unreadable, self.text_start == Some(xid))
    }

    /// Called by the background task for the response `msg` with `xid`.
    /// Only the task decides here whether the session started and whether
    /// the touch id is kept, under the lock that the close holds.
    ///
    /// For the answer to the `_sessionStart` of the connect: keeps the
    /// combined session id when the answer has no error and a `_sid` that
    /// can be read, and comes before the deadline. Returns the error to
    /// pass on to the connect for an answer without an error whose `_sid`
    /// cannot be read.
    ///
    /// For the answer to the `_touchStart` of the connect: keeps the touch
    /// id by the same rule.
    ///
    /// Reads the clock only for these two answers.
    fn start_answered(&mut self, xid: u32, msg: &Message<'_>) -> Option<ratv_companion::Error> {
        if let StartWait::Waiting { xid: x, deadline } = self.session_start
            && x == xid
        {
            let in_time = tokio::time::Instant::now() < deadline;
            self.session_start = if in_time {
                StartWait::None
            } else {
                StartWait::Late
            };
            if msg.error().is_some() {
                return None;
            }
            return match message::session_start_response(msg) {
                Ok(device) => {
                    if in_time {
                        self.session_id = message::combined_session_id(device, self.own_session_id);
                    }
                    None
                }
                Err(err) => Some(err),
            };
        }
        if let Some((x, deadline)) = self.touch_start
            && x == xid
        {
            self.touch_start = None;
            if tokio::time::Instant::now() < deadline && msg.error().is_none() {
                self.touch_id = message::touch_start_response(msg);
            }
        }
        None
    }
}

impl Shared {
    /// Records the power state from an event. Keeps the first time of a
    /// sleep, so a repeated asleep event does not move it. An awake,
    /// screensaver or idle state changes `wake_epoch`.
    fn power_event(&self, state: AttentionState) {
        self.attention
            .store(attention_code(state), Ordering::Relaxed);
        let mut at = self
            .asleep_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match state {
            AttentionState::Asleep => {
                at.get_or_insert_with(tokio::time::Instant::now);
            }
            AttentionState::Unknown => {}
            _ => {
                *at = None;
                self.wake_epoch.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Updates the sleep start after a press or a click that worked. A
    /// Sleep key stores it when none is known. A Wake key sent at `sent`,
    /// 6 s or more after the start, clears it; an earlier Wake can be
    /// ignored by the device, so it keeps the start. A Sleep key changes
    /// `wake_epoch`.
    fn clicked(&self, command: HidCommand, sent: tokio::time::Instant) {
        if !matches!(command, HidCommand::Sleep | HidCommand::Wake) {
            return;
        }
        let mut at = self
            .asleep_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if command == HidCommand::Sleep {
            at.get_or_insert_with(tokio::time::Instant::now);
            self.wake_epoch.fetch_add(1, Ordering::Relaxed);
        } else if at.is_some_and(|t| sent.saturating_duration_since(t) >= WAKE_AFTER_SLEEP) {
            *at = None;
        }
    }

    /// Time to wait before a Wake works, after the device started to sleep.
    fn wake_wait(&self) -> Option<Duration> {
        let at = *self
            .asleep_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        at.and_then(|t| WAKE_AFTER_SLEEP.checked_sub(t.elapsed()))
            .filter(|d| !d.is_zero())
    }

    /// Sets `now_playing_known` to `new` if it is `old`.
    fn set_now_playing(&self, old: u8, new: u8) {
        let flag = &self.now_playing_known;
        let _ = flag.compare_exchange(old, new, Ordering::Release, Ordering::Relaxed);
    }

    /// After the connect fetches. An answer without an error to the now
    /// playing fetch makes the value known, unless an event that could not
    /// be read came first.
    /// Without an answer to the screen fetch, the first screen event is a
    /// real change, so it is sent.
    fn fetches_answered(&self, now_playing: bool, screen: bool) {
        if now_playing {
            self.set_now_playing(NP_UNKNOWN, NP_KNOWN);
        }
        self.screen_fetch_done.fetch_or(!screen, Ordering::Relaxed);
    }

    /// After the connect fetches. Stores the Siri setting from the reply to
    /// [`FetchSiriStatus`] when it can be read, else from the [`SystemInfo`]
    /// reply `info`. The Siri setting is optional, so replies that cannot be
    /// read only leave it unknown.
    fn siri_answered(&self, info: &[u8], status: Option<&[u8]>) {
        let enabled = |reply, read: fn(&Message<'_>) -> Option<bool>| {
            Message::decode(reply).ok().and_then(|m| read(&m))
        };
        let siri = status
            .and_then(|reply| enabled(reply, message::siri_status_enabled))
            .or_else(|| enabled(info, message::siri_enabled));
        tracing::debug!(?siri, "Siri enabled");
        // An `Event::SiriStatus` may have come first. It is newer.
        let flag = &self.siri_enabled;
        let _ = flag.compare_exchange(0, to_flag(siri), Ordering::Relaxed, Ordering::Relaxed);
    }

    /// After the connect fetches. `no_now_playing` and `no_power` are true
    /// if that fetch got no answer in time. Picks the request that
    /// [`Client::refresh`] waits for.
    fn set_refresh_probe(&self, no_now_playing: bool, no_power: bool) {
        let probe = match (no_now_playing, no_power) {
            (false, _) => PROBE_NOW_PLAYING,
            (true, false) => PROBE_POWER,
            (true, true) => PROBE_NONE,
        };
        self.refresh_probe.store(probe, Ordering::Relaxed);
    }

    /// After a power state fetch of the connect or of [`Client::refresh`].
    /// `span` is the session span for the log.
    fn power_answered(&self, reply: Result<Bytes, Error>, span: &Span) {
        let state = reply.and_then(|r| Ok(message::attention_response(&Message::decode(&r)?)?));
        match state {
            Ok(state) => self.power_fetched(state),
            Err(err) => tracing::debug!(parent: span, %err, "FetchAttentionState failed"),
        }
    }

    /// Records a power state fetch answer if no state is known yet. An
    /// unknown answer is not stored, so a later answer can still set it.
    fn power_fetched(&self, state: AttentionState) {
        if state == AttentionState::Unknown {
            return;
        }
        // Each change after the interest comes as an event, so an event
        // that came first is as new as this answer or newer. A change
        // between the fetch of the connect and its registrations is not seen.
        let code = attention_code(state);
        let flag = &self.attention;
        let _ = flag.compare_exchange(NO_ATTENTION, code, Ordering::Relaxed, Ordering::Relaxed);
    }

    /// Sets the media control form to `form` if no form is set, and logs
    /// it. Returns the form of the connection after the call.
    fn set_media_form(&self, form: u8) -> u8 {
        let set = self.media_form.compare_exchange(
            FORM_UNSET,
            form,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        match set {
            Ok(_) => {
                let name = if form == FORM_STATUS {
                    "status"
                } else {
                    "legacy"
                };
                tracing::debug!(form = name, "media control form");
                form
            }
            Err(set) => set,
        }
    }

    /// True if `id` names a media control flags event that does not count
    /// for this connection: the event of the form that is not in use, or
    /// either event while no form is set. Reads the form only for these
    /// two names.
    fn unused_flags_event(&self, id: Option<&str>) -> bool {
        let form = match id {
            Some(event::MEDIA_CONTROL) => FORM_LEGACY,
            Some(event::MEDIA_CONTROL_STATUS) => FORM_STATUS,
            _ => return false,
        };
        self.media_form.load(Ordering::Relaxed) != form
    }

    /// Clears the kept id of [`Shared::media_fetch`] if it is still `xid`,
    /// so the id of a newer fetch stays.
    fn forget_media_fetch(&self, xid: u32) {
        let kept = &self.media_fetch;
        let _ = kept.compare_exchange(xid, 0, Ordering::Relaxed, Ordering::Relaxed);
    }

    /// Called by the background task for the response `msg` whose `_x` is
    /// the kept id `xid` of [`Shared::media_fetch`], so the form and the
    /// flags change in the order in which the device sent its messages.
    ///
    /// An answer without an error sets the status form if no form is set.
    /// When the form is then the status form and the answer has flags,
    /// they are stored and one [`Event::MediaControl`] is sent, as for a
    /// flags event. An error answer, an answer without flags, and an
    /// answer in the legacy form store nothing and send no event. Then
    /// the kept id is cleared.
    fn media_fetch_answered(&self, xid: u32, msg: &Message<'_>, events: &broadcast::Sender<Event>) {
        if msg.error().is_none()
            && self.set_media_form(FORM_STATUS) == FORM_STATUS
            && let Some(flags) = message::media_control_status(msg)
        {
            self.media_controls
                .store(MEDIA_KNOWN | u64::from(flags.0), Ordering::Relaxed);
            let _ = events.send(Event::MediaControl(flags));
        }
        self.forget_media_fetch(xid);
    }

    /// Locks the outbox. A panic while locked cannot leave it invalid.
    fn outbox(&self) -> MutexGuard<'_, Outbox> {
        self.outbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Locks the text state. Take this lock before the one of the outbox
    /// when both are needed.
    fn text(&self) -> MutexGuard<'_, TextState> {
        self.text.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Called by the background task for the response `msg` with the `_x`
    /// of the `_tiStart` that waits. An answer in time without an error
    /// starts the text session and sets the kept field from its payload.
    /// An error answer in time ends the wait with that error. An answer
    /// at or after the deadline, or to a `_tiStart` that does not wait
    /// anymore, is dropped.
    fn text_start_answered(&self, xid: u32, msg: &Message<'_>) {
        // Decoded before the lock.
        let answer = msg
            .error()
            .map_or_else(|| Ok(text_input::payload(msg)), Err);
        let mut state = self.text();
        let wait = match state.session {
            TextSession::Waiting(wait)
                if wait.xid == xid && tokio::time::Instant::now() < wait.deadline =>
            {
                wait
            }
            _ => {
                tracing::debug!(xid, "late _tiStart answer dropped");
                return;
            }
        };
        let result = match answer {
            Ok(read) => {
                state.kept = Kept::started(read);
                state.session = TextSession::Started;
                Ok(())
            }
            Err(err) => {
                state.session = TextSession::NotStarted;
                tracing::debug!(xid, %err, "_tiStart failed");
                Err(TextStartError::Device(err))
            }
        };
        {
            let mut out = self.outbox();
            out.text_start = None;
            out.text_started = result.is_ok();
        }
        state.finished = Some((wait.generation, result));
        drop(state);
        self.text_changed.notify_waiters();
    }

    /// Called by the background task for a text event of the device,
    /// before the event is sent to the receivers. Sets the kept field from
    /// the payload of `msg`.
    fn text_event(&self, event: Event, msg: &Message<'_>) {
        // Decoded before the lock.
        let read = match event {
            Event::TextInputStarted | Event::TextInputChanged => text_input::payload(msg),
            _ => Ok(None),
        };
        let mut state = self.text();
        match event {
            Event::TextInputChanged => state.kept.changed(read),
            // `_tiStarted` is a new field. `_tiStopped` has no payload: no field.
            _ => state.kept = Kept::started(read),
        }
    }

    /// Called when the background task ends. Drops the kept field and the
    /// text session, and wakes the calls that wait for a `_tiStart`. The
    /// result of the last finished `_tiStart` stays for the calls that
    /// waited for it.
    fn close_text(&self) {
        {
            let mut state = self.text();
            state.kept = Kept::None;
            state.session = TextSession::NotStarted;
            state.closed = true;
        }
        self.text_changed.notify_waiters();
    }
}

impl Client {
    /// Connects to `addr`, runs pair-verify and starts a session.
    /// Fails with [`Error::InvalidArgument`] if `options` has a time limit of
    /// zero or an empty `airplay_password`.
    ///
    /// The start messages follow the order of the iPhone remote of iOS
    /// 27.3.1. The connect registers for the events `MediaControlStatus`,
    /// `SiriStatus`, `TVSystemStatus`, `SystemStatus`, `SupportedActions`
    /// and `NowPlayingInfo`, one `_interest` event for each, and for `_iMC`
    /// when the device does not answer `FetchMediaControlStatus` without an
    /// error within the time limit of a connect step. It registers for
    /// the text events `_tiStarted`, `_tiStopped` and `_tiC` in the same
    /// way, right before `_tiStart`, when `TVRCSessionStart` is answered
    /// or its time limit passed. It returns when
    /// each start request is answered or the time limit of a connect step
    /// passed, counted once for all of them. Only `_systemInfo` and
    /// `_sessionStart` must work; the connect fails when one of them fails.
    ///
    /// The connect sets the media control form of the connection. The form
    /// does not change while the connection is open.
    ///
    /// - Status form: the device answered `FetchMediaControlStatus` without an error within the
    ///   time limit of a connect step. [`media`](Self::media), [`volume`](Self::volume) and
    ///   [`set_volume`](Self::set_volume) send `MediaControlCommand`. The flags of
    ///   [`media_controls`](Self::media_controls) come from that answer and from
    ///   `MediaControlStatus` events.
    /// - Legacy form: in every other case. The commands go as `_mcc`, and the flags come from
    ///   `_iMC` events. The `_iMC` registration is queued when the form is set, so the first flags
    ///   can come after this call returned, as an [`Event::MediaControl`], and
    ///   [`media_controls`](Self::media_controls) can be `None` right after it.
    ///
    /// The TV closes an open connection that uses the same credentials.
    ///
    /// If this future is dropped before it ends, the connection closes: at
    /// once during pair-verify, else as when the client is dropped. The
    /// session counts as started when the library read a `_sessionStart`
    /// answer without an error and with a session id, within the time limit
    /// of a connect step. A drop after that sends the close messages of
    /// [`close`](Self::close) for the state at the drop, with no wait for
    /// answers: `TVRCSessionStop`, the `_interest` events that remove the
    /// registrations (the ones for `_tiStarted`, `_tiStopped` and `_tiC`
    /// only when their registration was queued), `_tiStop` when the text
    /// session is started, `_touchStop` when the library read a touch id,
    /// and `_sessionStop`. A drop before that sends no close message.
    ///
    /// A `_sessionStart` answer that the library reads after that time
    /// limit makes the connect fail with [`Error::Timeout`].
    pub async fn connect(
        addr: SocketAddr,
        credentials: &Credentials,
        options: &ClientOptions,
    ) -> Result<Self, Error> {
        options.check()?;
        let span = log::session("companion", Some(addr));
        async {
            options
                .connect_with_retry(|step| async move {
                    tracing::debug!("connecting");
                    let stream = tcp::connect(addr, step).await?;
                    Self::start(stream, credentials, options, step, Span::current()).await
                })
                .await
        }
        .instrument(span)
        .await
    }

    /// Same as [`Client::connect`] on an existing stream. `stall_timeout` is
    /// not used, because the stream cannot be opened again. A zero
    /// `stall_timeout` still fails with [`Error::InvalidArgument`].
    ///
    /// If this future is dropped before it ends, the connection closes: at
    /// once during pair-verify, else as when the client is dropped. See
    /// [`Client::connect`] for the close messages that the drop sends.
    pub async fn connect_stream<S>(
        stream: S,
        credentials: &Credentials,
        options: &ClientOptions,
    ) -> Result<Self, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        options.check()?;
        let span = log::session("companion", None);
        Self::start(
            stream,
            credentials,
            options,
            options.connect_step(),
            span.clone(),
        )
        .instrument(span)
        .await
    }

    /// `step` is the time to wait for each connect step.
    async fn start<S>(
        mut stream: S,
        credentials: &Credentials,
        options: &ClientOptions,
        step: Duration,
        span: Span,
    ) -> Result<Self, Error>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let mut conn = Connection::new();
        let limits = (step, step.min(options.write_timeout));
        let secret = verify(&mut stream, &mut conn, credentials, limits).await?;
        conn.enable_encryption(&secret);
        tracing::debug!("pair-verify done");

        let shared = Arc::new(Shared::default());
        let (link_tx, link) = Link::new();
        touch::start_clock();
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let (np_tx, now_playing) = watch::channel(NowPlaying::default());
        let io = (stream, conn, options.write_timeout);
        tokio::spawn(
            run(io, shared.clone(), link_tx, events.clone(), np_tx).instrument(span.clone()),
        );
        let client = Self {
            inner: Arc::new(Inner {
                shared: shared.clone(),
                link,
                events: events.downgrade(),
                now_playing,
                xid: AtomicU32::new(nonzero_id(rng::u32())),
                timeout: options.timeout,
                silent: SilentTimeouts::default(),
                max_silent_timeouts: options.max_silent_timeouts,
                siri_active: AtomicBool::new(false),
                launch_legacy: AtomicBool::new(false),
                span,
            }),
        };

        let mut rp_id = [0; mac::TEXT_LEN];
        let rp_id = options.device_id_for(credentials).encode(&mut rp_id);
        let ours = take_id(&SESSION_IDS);
        let info = SystemInfo {
            name: &options.name,
            model: &options.model,
            client_id: credentials.client_id(),
            rp_id,
            pub_id: rp_id,
        };
        let session = SessionStart { session_id: ours };
        let register = |name| client.register(name);
        // One limit for all start requests. The messages below are queued
        // here, in the order of the iPhone remote, with no wait;
        // `_touchStart`, the text registrations and `_tiStart` follow in
        // `touch_text`. Replies are matched by xid. An optional request
        // that gets no answer does not fail the connect.
        let deadline = deadline_after(step);
        let info = client.start_request(&info, deadline);
        // The background task reads the answer first and keeps the session
        // id, so a drop of this future still stops the session.
        let session = client.start_request_noted(&session, deadline, |out, xid| {
            out.own_session_id = ours;
            out.session_start = StartWait::Waiting { xid, deadline };
        });
        let tv_remote = client.start_request(&TvRemoteSessionStart, deadline);
        let media = register(event::MEDIA_CONTROL_STATUS);
        // Its result sets the media control form. In the legacy form the
        // `_iMC` registration follows in `start_media_fetch`.
        let flags = client.start_media_fetch(deadline);
        let siri_status = register(event::SIRI_STATUS);
        let siri = client.start_request(&FetchSiriStatus, deadline);
        // Before its registration, as the iPhone remote sends it.
        let power = client.start_request(&FetchAttentionState, deadline);
        let tv_status = register(event::TV_SYSTEM_STATUS);
        let status = register(event::SYSTEM_STATUS);
        let actions_interest = register(event::SUPPORTED_ACTIONS);
        // The device then sends the current state as an event.
        let actions = client.start_request(&FetchSupportedActions, deadline);
        let playing_interest = register(event::NOW_PLAYING_INFO);
        // The device then sends what plays as an event.
        let playing = client.start_request(&FetchNowPlaying, deadline);
        // Queued when `TVRCSessionStart` is answered, as the iPhone remote
        // does. Also after an error answer, and at the deadline, so that an
        // older device that does not know it still gets its touch session.
        let touch_text = async {
            let tv_remote = tv_remote.await;
            let (touch, text, text_interest) = client.start_touch_and_text(deadline).await;
            (tv_remote, touch, text, text_interest)
        };
        let all = tokio::join!(
            info, session, touch_text, flags, siri, power, actions, playing
        );
        let (info, session, touch_text, flags, siri, power, actions, playing) = all;
        let (tv_remote, touch_start, text_input, text_interest) = touch_text;
        // First: the error of `_sessionStart` is the error of the connect,
        // also when another start request failed.
        client.session_answered(session)?;
        let info = info.map_err(|err| client.connect_error(err))?;
        shared.siri_answered(&info, siri.as_deref().ok());
        // A reply that cannot be read counts as one without a source version.
        let has = Message::decode(&info).map_or(true, |m| message::has_toggle_captions(&m));
        shared.has_toggle_captions.store(has, Ordering::Relaxed);
        // If the device sent the now playing event, it came before this reply.
        shared.fetches_answered(playing.is_ok(), actions.is_ok());
        shared.set_refresh_probe(unanswered(&playing), unanswered(&power));
        shared.power_answered(power, &client.inner.span);
        // Older tvOS versions may not support these.
        log_failed(&[
            ("_touchStart", touch_start),
            ("TVRCSessionStart", tv_remote),
            ("FetchMediaControlStatus", flags),
            ("FetchSupportedActionsEvent", actions),
            ("FetchCurrentNowPlayingInfoEvent", playing),
            ("FetchSiriStatus", siri),
        ]);
        log_failed(&[("_tiStart", text_input)]);
        media
            .and(siri_status)
            .and(tv_status)
            .and(status)
            .and(actions_interest)
            .and(playing_interest)
            .and(text_interest)
            .map_err(|err| client.connect_error(err))?;
        tracing::debug!("connected");
        Ok(client)
    }

    /// Queues the `_interest` event that registers the event `name`.
    fn register(&self, name: &str) -> Result<(), Error> {
        let interest = Interest {
            register: &[name],
            deregister: &[],
        };
        self.queue_event(&interest, false)
    }

    /// Queues the `FetchMediaControlStatus` of the connect at once and
    /// returns the wait for its answer, as
    /// [`start_request`](Self::start_request). The result sets the media
    /// control form of the connection.
    ///
    /// The background task reads the answer: one without an error sets the
    /// status form, see [`Shared::media_fetch_answered`]. On an error
    /// answer, at `deadline`, and when the request cannot be queued, this
    /// wait sets the legacy form if no form is set, and then queues the
    /// `_iMC` registration at once. That registration is optional: when it
    /// cannot be queued, the case is logged and the connect goes on.
    fn start_media_fetch(
        &self,
        deadline: tokio::time::Instant,
    ) -> impl Future<Output = Result<Bytes, Error>> + use<'_> {
        let xid = self.next_xid();
        let shared = &self.inner.shared;
        // Kept before the request is queued, so the task knows the answer.
        shared.media_fetch.store(xid, Ordering::Relaxed);
        let fetch = self.start_request_as(xid, &FetchMediaControlStatus, deadline, |_, _| {});
        async move {
            let result = fetch.await;
            if result.is_err() {
                let form = shared.set_media_form(FORM_LEGACY);
                shared.forget_media_fetch(xid);
                // The task set the status form first when the answer and
                // the deadline came at the same time.
                if form == FORM_LEGACY
                    && let Err(err) = self.register(event::MEDIA_CONTROL)
                {
                    tracing::debug!(%err, "_iMC registration not queued");
                }
            }
            result
        }
    }

    /// Queues `FetchMediaControlStatus` for [`refresh`](Self::refresh) and
    /// keeps its `_x` in [`Shared::media_fetch`], in the place of the id of
    /// an older fetch. No call waits for the answer: the background task
    /// reads it, see [`Shared::media_fetch_answered`]. When the request
    /// cannot be queued, the kept id is cleared if it is still this one.
    fn queue_media_fetch(&self) -> Result<(), Error> {
        let xid = self.next_xid();
        let id = FetchMediaControlStatus::ID;
        tracing::trace!(parent: &self.inner.span, id, xid, "request");
        let shared = &self.inner.shared;
        shared.media_fetch.store(xid, Ordering::Relaxed);
        self.queue(&FetchMediaControlStatus, xid, None, false)
            .map(drop)
            .inspect_err(|_| shared.forget_media_fetch(xid))
    }

    /// Queues `_touchStart`, the registration of the text events and
    /// `_tiStart` for the connect, in this order, and waits for the two
    /// answers until `deadline`. Returns the results of `_touchStart`, of
    /// `_tiStart` and of the registration.
    async fn start_touch_and_text(
        &self,
        deadline: tokio::time::Instant,
    ) -> (Result<Bytes, Error>, Result<(), Error>, Result<(), Error>) {
        // The background task keeps the touch id of the answer.
        let touch = self.start_request_noted(&TouchStart::default(), deadline, |out, xid| {
            out.touch_start = Some((xid, deadline));
        });
        // The device sends its text events only after their registration,
        // which the iPhone remote sends before `_tiStart`.
        let text_interest = self.register_text_events();
        // Starts the text session. The answer has the focused field.
        let text = self.start_text(deadline);
        let (touch, text) = tokio::join!(touch, text);
        (touch, text, text_interest)
    }

    /// Result of the `_sessionStart` of the connect, after all start
    /// requests ended. `reply` is what the wait for its answer gave. The
    /// background task alone decides whether the session started: it is
    /// started only when the task kept the session id. Else this fails
    /// with [`Error::Timeout`] for an answer that the task read after the
    /// deadline, else with the error that the task passed on, or with the
    /// error of the request when no answer came.
    fn session_answered(&self, reply: Result<Bytes, Error>) -> Result<(), Error> {
        let late = {
            let out = self.inner.shared.outbox();
            if out.session_id != 0 {
                return Ok(());
            }
            out.session_start == StartWait::Late
        };
        if late {
            return Err(Error::Timeout);
        }
        Err(reply.map_or_else(|err| self.connect_error(err), |_| Error::Timeout))
    }

    /// Queues the registration of [`TEXT_EVENTS`] for the connect, one
    /// `_interest` event for each name, and notes under the same lock that
    /// the close must remove them. Returns the first error.
    fn register_text_events(&self) -> Result<(), Error> {
        let mut result = Ok(());
        {
            let mut out = self.inner.shared.outbox();
            // Checked while locked: the task clears `pending` after the link closes.
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            for name in TEXT_EVENTS {
                let interest = Interest {
                    register: &[name],
                    deregister: &[],
                };
                let xid = self.next_xid();
                let id = <Interest<'_> as Outgoing>::ID;
                tracing::trace!(parent: &self.inner.span, id, xid, "event");
                match out.push(&interest, xid, false) {
                    Ok(_) => out.text_registered = true,
                    Err(err) => result = result.and(Err(err)),
                }
            }
        }
        self.inner.shared.wake.notify_one();
        result
    }

    /// Queues the `_tiStart` of the connect at once and returns the wait
    /// for its result, which ends at `deadline`. The background task reads
    /// the answer. Without an answer at `deadline` the request stays
    /// queued, and the text session is not started.
    fn start_text(
        &self,
        deadline: tokio::time::Instant,
    ) -> impl Future<Output = Result<(), Error>> + use<'_> {
        let queued = self.queue_text_start(&mut self.inner.shared.text(), deadline, true);
        async move {
            let generation = queued?;
            let result = self.text_start_result(generation, deadline).await;
            result.unwrap_or(Err(Error::Timeout))
        }
    }

    /// Queues `_tiStart` and sets the text session to "waiting" until
    /// `deadline`. `connect` is true for the one of the connect. Call it
    /// with the lock of the text state, when no `_tiStart` waits. Returns
    /// the number of this `_tiStart`. Fails when the request cannot be
    /// queued; the text session then stays as it is.
    fn queue_text_start(
        &self,
        state: &mut TextState,
        deadline: tokio::time::Instant,
        connect: bool,
    ) -> Result<u64, Error> {
        let xid = self.next_xid();
        let id = <TextInputStart as Outgoing>::ID;
        tracing::trace!(parent: &self.inner.span, id, xid, "request");
        let queued = {
            let mut out = self.inner.shared.outbox();
            // Checked while locked: the task takes nothing after the link closes.
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            let queued = out.push(&TextInputStart, xid, false)?;
            out.text_start = Some(xid);
            queued
        };
        self.inner.shared.wake.notify_one();
        state.generation += 1;
        let generation = state.generation;
        state.session = TextSession::Waiting(TextStartWait {
            deadline,
            xid,
            queued,
            generation,
            connect,
        });
        Ok(generation)
    }

    /// Ends the wait for the `_tiStart` of `wait`, whose deadline passed:
    /// the text session is not started. A `_tiStart` of a text call that
    /// is still in the outbox is removed. The background task then drops
    /// a late answer as a response without a request. This timeout does
    /// not count toward [`ClientOptions::max_silent_timeouts`].
    fn text_start_timed_out(&self, state: &mut TextState, wait: TextStartWait) {
        let removed = {
            let mut out = self.inner.shared.outbox();
            if out.text_start == Some(wait.xid) {
                out.text_start = None;
            }
            !wait.connect && out.remove(wait.queued)
        };
        let id = <TextInputStart as Outgoing>::ID;
        let xid = wait.xid;
        tracing::debug!(parent: &self.inner.span, id, xid, removed, "request timed out");
        state.session = TextSession::NotStarted;
        let err = if removed {
            // Never sent.
            TextStartError::SendTimeout
        } else {
            TextStartError::NoAnswer
        };
        state.finished = Some((wait.generation, Err(err)));
        self.inner.shared.text_changed.notify_waiters();
    }

    /// Waits for the result of the `_tiStart` with the number
    /// `generation`, at most until its `deadline`. Each call that waits
    /// for one `_tiStart` gets the same result:
    ///
    /// - `Ok`: the text session is started.
    /// - The error answer of the device.
    /// - [`Error::NoAnswer`] without an answer at the deadline.
    /// - [`Error::SendTimeout`] when the request was still in the outbox at the deadline; it is
    ///   removed.
    /// - [`Error::Disconnected`] when the connection closed during the wait, also when the request
    ///   was still in the outbox (a plain request then fails with [`Error::Closed`]).
    ///
    /// `None` when a newer `_tiStart` finished before this call read the
    /// result: the caller starts again.
    async fn text_start_result(
        &self,
        generation: u64,
        deadline: tokio::time::Instant,
    ) -> Option<Result<(), Error>> {
        let shared = &self.inner.shared;
        loop {
            let mut changed = std::pin::pin!(shared.text_changed.notified());
            // Registered before the check, so a change after the check
            // still wakes this call.
            changed.as_mut().enable();
            {
                let mut state = shared.text();
                match &state.finished {
                    Some((finished, result)) if *finished == generation => {
                        return Some(result.clone().map_err(Error::from));
                    }
                    Some((finished, _)) if *finished > generation => return None,
                    _ => {}
                }
                if state.closed {
                    return Some(Err(Error::Disconnected));
                }
                match state.session {
                    TextSession::Waiting(wait) if wait.generation == generation => {
                        if tokio::time::Instant::now() >= wait.deadline {
                            self.text_start_timed_out(&mut state, wait);
                            continue;
                        }
                    }
                    _ => return None,
                }
            }
            let _ = tokio::time::timeout_at(deadline, changed).await;
        }
    }

    /// Start of each text call. Runs `call` with the text state of a
    /// started text session, under the lock of the text state.
    ///
    /// Fails with [`Error::Closed`] on a closed connection. While the text
    /// session is not started, it waits for the `_tiStart` that waits, or
    /// queues one when none waits, with the timeout from now as its limit,
    /// and fails with the error of that wait, see
    /// [`text_start_result`](Self::text_start_result). A `_tiStart` whose
    /// deadline passed with no call that waited for it is ended first. A
    /// `_tiStart` that cannot be queued fails only this call.
    async fn with_text<T>(
        &self,
        call: impl FnOnce(&mut TextState) -> Result<T, Error>,
    ) -> Result<T, Error> {
        loop {
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            let (generation, deadline) = {
                let mut state = self.inner.shared.text();
                if state.closed {
                    return Err(Error::Closed);
                }
                let session = state.session;
                match session {
                    TextSession::Started => return call(&mut state),
                    TextSession::Waiting(wait) if tokio::time::Instant::now() < wait.deadline => {
                        (wait.generation, wait.deadline)
                    }
                    TextSession::Waiting(wait) => {
                        self.text_start_timed_out(&mut state, wait);
                        let deadline = self.deadline();
                        (
                            self.queue_text_start(&mut state, deadline, false)?,
                            deadline,
                        )
                    }
                    TextSession::NotStarted => {
                        let deadline = self.deadline();
                        (
                            self.queue_text_start(&mut state, deadline, false)?,
                            deadline,
                        )
                    }
                }
            };
            if let Some(result) = self.text_start_result(generation, deadline).await {
                result?;
            }
        }
    }

    /// Makes `change` to the focused text field as one step, under the
    /// lock of the text state `state`: builds one `_tiC` event from the
    /// kept field, queues it, and makes the same change to the kept field.
    /// Sends nothing and returns `Ok` when there is nothing to send. When
    /// the event cannot be queued, the kept field stays as it is.
    fn queue_text_change(
        &self,
        state: &mut TextState,
        change: TextChange<'_>,
    ) -> Result<(), Error> {
        change_kept_text(
            &mut state.kept,
            change,
            ratv_companion::MAX_MESSAGE_LEN,
            |event| self.queue_event(event, false),
        )
    }

    /// Runs a text call that makes `change`.
    async fn change_text(&self, change: TextChange<'_>) -> Result<(), Error> {
        self.with_text(|state| self.queue_text_change(state, change))
            .await
    }

    /// Error of a connect request. If it only says that the connection
    /// closed, and the background task gave a reason that says more, the
    /// result is a copy of that reason. A write that hit the write limit
    /// gives [`Error::Timeout`], as on the MRP path.
    fn connect_error(&self, err: Error) -> Error {
        if !matches!(err, Error::Closed | Error::Disconnected) {
            return err;
        }
        match self.inner.link.reason().as_deref() {
            Some(Error::Timeout) => Error::Timeout,
            Some(Error::Companion(reason)) => Error::Companion(reason.clone()),
            Some(Error::Io(reason)) => Error::Io(
                reason
                    .raw_os_error()
                    .map_or_else(|| reason.kind().into(), std::io::Error::from_raw_os_error),
            ),
            _ => err,
        }
    }

    fn next_xid(&self) -> u32 {
        take_id(&self.inner.xid)
    }

    /// Queues a start request of the connect at once and returns the wait for
    /// its answer. The wait ends at `deadline` with [`Error::Timeout`]; the
    /// request then stays queued, and the timeout does not count toward
    /// [`ClientOptions::max_silent_timeouts`].
    fn start_request<'a, M: Outgoing>(
        &'a self,
        msg: &M,
        deadline: tokio::time::Instant,
    ) -> impl Future<Output = Result<Bytes, Error>> + use<'a, M> {
        self.start_request_noted(msg, deadline, |_, _| {})
    }

    /// As [`start_request`](Self::start_request). When the request is
    /// queued, `note` gets the outbox and the `_x` of the request, under
    /// the lock that queued it.
    fn start_request_noted<'a, M: Outgoing, N: FnOnce(&mut Outbox, u32)>(
        &'a self,
        msg: &M,
        deadline: tokio::time::Instant,
        note: N,
    ) -> impl Future<Output = Result<Bytes, Error>> + use<'a, M, N> {
        self.start_request_as(self.next_xid(), msg, deadline, note)
    }

    /// As [`start_request_noted`](Self::start_request_noted), with `xid` as
    /// the `_x` of the request.
    fn start_request_as<'a, M: Outgoing, N: FnOnce(&mut Outbox, u32)>(
        &'a self,
        xid: u32,
        msg: &M,
        deadline: tokio::time::Instant,
        note: N,
    ) -> impl Future<Output = Result<Bytes, Error>> + use<'a, M, N> {
        tracing::trace!(parent: &self.inner.span, id = M::ID, xid, "request");
        let start = Instant::now();
        let (reply, rx) = oneshot::channel();
        let queued = self.queue_noted(msg, xid, Some(reply), false, |out| note(out, xid));
        async move {
            let queued = queued?;
            let reply = tokio::time::timeout_at(deadline, rx).await?;
            self.answer(M::ID, xid, start, queued, reply)
        }
    }

    /// Sends a request and returns the raw response payload.
    /// Decode it with [`Message::decode`]. Device errors are returned as `Err`.
    ///
    /// Fails with [`Error::Closed`] if the connection was closed before the
    /// request was sent, with [`Error::QueueFull`] if the outbox is full, and
    /// with [`Error::SendTimeout`] if the request was still in the outbox
    /// after the time limit. All three mean that it was not sent, see
    /// [`Error::is_not_sent`].
    /// A request that is too large ([`Error::is_too_large`]) is not sent
    /// either.
    /// Fails with [`Error::NoAnswer`] if the request left the outbox but got
    /// no answer in time; it may still be in the write, or it may have been
    /// sent. Fails with [`Error::Disconnected`] if the connection closed after
    /// the request left the outbox; then it may have been sent.
    /// If the returned future is dropped, the request may still be sent.
    pub async fn request<M: Outgoing + Sync>(&self, msg: &M) -> Result<Bytes, Error> {
        self.send_request(msg, false).await
    }

    /// Like [`request`](Self::request) for a button or Siri release, which
    /// skips the outbox size limit.
    pub(super) async fn release_request<M: Outgoing + Sync>(
        &self,
        msg: &M,
    ) -> Result<Bytes, Error> {
        self.send_request(msg, true).await
    }

    /// Sends a request and waits at most the timeout for the response. A
    /// `release` skips the outbox size limit. A timeout counts toward
    /// [`ClientOptions::max_silent_timeouts`].
    async fn send_request<M: Outgoing + Sync>(
        &self,
        msg: &M,
        release: bool,
    ) -> Result<Bytes, Error> {
        let xid = self.next_xid();
        tracing::trace!(parent: &self.inner.span, id = M::ID, xid, "request");
        let start = Instant::now();
        let (reply, rx) = oneshot::channel();
        let reads = self.inner.shared.reads.load(Ordering::Relaxed);
        let seq = self.inner.silent.seq.load(Ordering::Relaxed);
        let queued = self.queue(msg, xid, Some(reply), release)?;
        let Ok(reply) = tokio::time::timeout(self.inner.timeout, rx).await else {
            let removed = self.inner.shared.outbox().remove(queued);
            tracing::debug!(parent: &self.inner.span, id = M::ID, xid, removed, "request timed out");
            if removed {
                // Never sent, so it does not show that the device stopped answering.
                return Err(Error::SendTimeout(M::ID));
            }
            self.timed_out(reads, seq);
            return Err(Error::NoAnswer(M::ID));
        };
        self.inner.silent.count.store(0, Ordering::Relaxed);
        self.answer(M::ID, xid, start, queued, reply)
    }

    /// The result of the request `id` with `xid`, queued at `start`, from
    /// what its reply channel gave.
    fn answer(
        &self,
        id: &'static str,
        xid: u32,
        start: Instant,
        queued: Queued,
        reply: Result<Reply, oneshot::error::RecvError>,
    ) -> Result<Bytes, Error> {
        let Ok(reply) = reply else {
            // The connection closed. A message that is still queued was not sent.
            let removed = self.inner.shared.outbox().remove(queued);
            return Err(if removed {
                Error::Closed
            } else {
                Error::Disconnected
            });
        };
        let elapsed = start.elapsed();
        match reply {
            Ok(bytes) => {
                tracing::trace!(parent: &self.inner.span, id, xid, ?elapsed, "response");
                Ok(bytes)
            }
            Err(err) => {
                tracing::debug!(parent: &self.inner.span, id, xid, ?elapsed, %err, "request failed");
                Err(err.into())
            }
        }
    }

    /// Ends the connection after requests, one after the other, time out
    /// while the device sends nothing. TCP keepalive does not run while sent
    /// data waits for acknowledgement, so this finds a device that is gone.
    /// `reads_before` and `seq` are the values from the start of the request.
    /// See [`ClientOptions::max_silent_timeouts`].
    fn timed_out(&self, reads_before: u64, seq: u64) {
        if self.inner.shared.reads.load(Ordering::Relaxed) != reads_before {
            self.inner.silent.count.store(0, Ordering::Relaxed);
            return;
        }
        let max = self.inner.max_silent_timeouts;
        if max == 0 {
            return;
        }
        // Another timeout was counted after this request started.
        if self
            .inner
            .silent
            .seq
            .compare_exchange(seq, seq + 1, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        let n = self.inner.silent.count.fetch_add(1, Ordering::Relaxed) + 1;
        if n >= max {
            tracing::debug!(parent: &self.inner.span, "device sends nothing");
            self.inner.shared.outbox().stalled = true;
            self.inner.shared.wake.notify_one();
        }
    }

    /// Sends an event (no response). `Ok` only means that the event was
    /// queued. Fails with [`Error::Closed`], [`Error::QueueFull`] or a too
    /// large event ([`Error::is_too_large`]); then it was not sent.
    #[allow(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "async, so waiting for queue space can be added without an API change"
    )]
    pub async fn send_event<M: Outgoing + Sync>(&self, msg: &M) -> Result<(), Error> {
        self.queue_event(msg, false)
    }

    /// Queues a message without waiting for a response.
    /// A `release` skips the outbox size limit.
    pub(super) fn queue_event<M: Outgoing>(&self, msg: &M, release: bool) -> Result<(), Error> {
        let xid = self.next_xid();
        tracing::trace!(parent: &self.inner.span, id = M::ID, xid, release, "event");
        self.queue(msg, xid, None, release).map(drop)
    }

    /// Flag that is true while a [`Siri`](super::Siri) exists.
    pub(super) fn siri_active(&self) -> &AtomicBool {
        &self.inner.siri_active
    }

    /// Number of Siri sessions that a Menu key ended so far.
    pub(super) fn siri_stops(&self) -> u32 {
        self.inner.shared.siri_stops.load(Ordering::Acquire)
    }

    /// Marks that a `_siriStop` is owed for the `_siriStart` that was queued.
    pub(super) fn owe_siri_stop(&self, ptt_flags: bool) {
        let owed = if ptt_flags { STOP_OWED_PTT } else { STOP_OWED };
        let flag = &self.inner.shared.siri_stop_owed;
        flag.store(owed, Ordering::Release);
    }

    /// Takes the owed `_siriStop`. `Some` with its `ptt_flags` for the one
    /// caller that must send it, or that decides to send none. `None` if no
    /// `_siriStop` is owed.
    pub(super) fn take_siri_stop(&self) -> Option<bool> {
        let flag = &self.inner.shared.siri_stop_owed;
        match flag.swap(STOP_NOT_OWED, Ordering::AcqRel) {
            STOP_NOT_OWED => None,
            owed => Some(owed == STOP_OWED_PTT),
        }
    }

    /// Ends the Siri session of this connection, if `_siriStart` was queued
    /// and no `_siriStop` was sent: queues `_siriStop`, which skips the
    /// outbox size limit.
    fn end_siri(&self) {
        let Some(ptt_flags) = self.take_siri_stop() else {
            return;
        };
        let stops = &self.inner.shared.siri_stops;
        stops.fetch_add(1, Ordering::Release);
        tracing::debug!(parent: &self.inner.span, "Siri ended by Menu");
        let _ = self.queue_event(&SiriStop { ptt_flags }, true);
    }

    /// Queues a request and returns at once. [`check_reply`](Self::check_reply)
    /// reads the answer. The time limit is the timeout, from now.
    /// Fails with [`Error::Closed`], [`Error::QueueFull`] or a too large
    /// request ([`Error::is_too_large`]); then it was not sent.
    pub(super) fn request_later<M: Outgoing>(&self, msg: &M) -> Result<PendingReply, Error> {
        let xid = self.next_xid();
        tracing::trace!(parent: &self.inner.span, id = M::ID, xid, "request");
        let (reply, rx) = oneshot::channel();
        let reads = self.inner.shared.reads.load(Ordering::Relaxed);
        let seq = self.inner.silent.seq.load(Ordering::Relaxed);
        // Before the request is queued, so nothing can fail after it.
        let deadline = self.deadline();
        let queued = self.queue(msg, xid, Some(reply), false)?;
        Ok(PendingReply {
            id: M::ID,
            xid,
            rx,
            deadline,
            queued,
            reads,
            seq,
        })
    }

    /// The time limit of a request that is queued now: the timeout from now.
    fn deadline(&self) -> tokio::time::Instant {
        deadline_after(self.inner.timeout)
    }

    /// Reads the answer to a request from [`request_later`](Self::request_later)
    /// without a wait. `None` while there is no answer and the time limit has
    /// not passed. Else the result that [`request`](Self::request) gives, with
    /// the same count toward [`ClientOptions::max_silent_timeouts`]. An answer
    /// that came after the time limit counts as an answer. After `Some`, do
    /// not call it again for this request.
    pub(super) fn check_reply(&self, pending: &mut PendingReply) -> Option<Result<(), Error>> {
        match pending.rx.try_recv() {
            Ok(reply) => Some(self.reply_read(pending, reply)),
            Err(oneshot::error::TryRecvError::Closed) => Some(Err(self.reply_closed(pending))),
            Err(oneshot::error::TryRecvError::Empty) => (tokio::time::Instant::now()
                >= pending.deadline)
                .then(|| Err(self.reply_timed_out(pending))),
        }
    }

    /// Waits for the answer to a request until its time limit. The result is
    /// the one of [`check_reply`](Self::check_reply).
    async fn wait_reply(&self, pending: &mut PendingReply) -> Result<(), Error> {
        match tokio::time::timeout_at(pending.deadline, &mut pending.rx).await {
            Ok(Ok(reply)) => self.reply_read(pending, reply),
            Ok(Err(_)) => Err(self.reply_closed(pending)),
            Err(_) => Err(self.reply_timed_out(pending)),
        }
    }

    /// The device answered the request of `pending`.
    fn reply_read(&self, pending: &PendingReply, reply: Reply) -> Result<(), Error> {
        self.inner.silent.count.store(0, Ordering::Relaxed);
        let (id, xid) = (pending.id, pending.xid);
        match reply {
            Ok(_) => {
                tracing::trace!(parent: &self.inner.span, id, xid, "response");
                Ok(())
            }
            Err(err) => {
                tracing::debug!(parent: &self.inner.span, id, xid, %err, "request failed");
                Err(err.into())
            }
        }
    }

    /// The connection closed before the answer to the request of `pending`.
    /// A request that is still queued was not sent; it is removed.
    fn reply_closed(&self, pending: &PendingReply) -> Error {
        if self.inner.shared.outbox().remove(pending.queued) {
            Error::Closed
        } else {
            Error::Disconnected
        }
    }

    /// The time limit of the request of `pending` passed. A request that is
    /// still queued is removed. Else the timeout counts toward
    /// [`ClientOptions::max_silent_timeouts`].
    fn reply_timed_out(&self, pending: &PendingReply) -> Error {
        let removed = self.inner.shared.outbox().remove(pending.queued);
        let (id, xid) = (pending.id, pending.xid);
        tracing::debug!(parent: &self.inner.span, id, xid, removed, "request timed out");
        if removed {
            // Never sent, so it does not show that the device stopped answering.
            return Error::SendTimeout(id);
        }
        self.timed_out(pending.reads, pending.seq);
        Error::NoAnswer(id)
    }

    /// Clicks the Siri key with one message and then presses it, as the
    /// iPhone remote does for its side button. Waits for both answers, at
    /// most the timeout in total. Returns the hold of the pressed key.
    ///
    /// Both requests are queued, or neither. When a wait fails, a request
    /// that is still in the outbox is removed. The release is queued when
    /// this fails or its future is dropped, unless the press was not sent.
    /// The click needs no release.
    pub(super) async fn press_siri_key(&self) -> Result<ButtonHold, Error> {
        let command = HidCommand::Siri;
        let (mut click, mut press) = self.queue_siri_key(command)?;
        let mut hold = ButtonHold {
            client: self.clone(),
            command,
            armed: true,
        };
        let result = match self.wait_reply(&mut click).await {
            Ok(()) => self.wait_reply(&mut press).await.inspect_err(|err| {
                // `Closed` or `SendTimeout`: the press was removed.
                hold.armed = !err.is_not_sent();
            }),
            Err(err) => {
                // No release without a press.
                if self.inner.shared.outbox().remove(press.queued) {
                    hold.armed = false;
                }
                Err(err)
            }
        };
        result.map(|()| hold)
    }

    /// Queues the click and the press of `command` as two requests, or
    /// neither: if the press does not fit, the click is removed again. Both
    /// have the same time limit and count as one silent timeout.
    fn queue_siri_key(&self, command: HidCommand) -> Result<(PendingReply, PendingReply), Error> {
        let (x1, x2) = (self.next_xid(), self.next_xid());
        let id = <Hid as Outgoing>::ID;
        tracing::trace!(parent: &self.inner.span, id, x1, x2, "requests");
        let ((reply1, rx1), (reply2, rx2)) = (oneshot::channel(), oneshot::channel());
        let reads = self.inner.shared.reads.load(Ordering::Relaxed);
        let seq = self.inner.silent.seq.load(Ordering::Relaxed);
        // Before the requests are queued, so nothing can fail between the
        // press and its hold.
        let deadline = self.deadline();
        let (q1, q2) = {
            let mut out = self.inner.shared.outbox();
            // Checked while locked: the task clears `pending` after the link closes.
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            let q1 = out.push(&HidClick { command }, x1, false)?;
            let down = Hid {
                command,
                state: ButtonState::Down,
            };
            let q2 = match out.push(&down, x2, false) {
                Ok(q2) => q2,
                Err(err) => {
                    // The task cannot take the click while the outbox is locked.
                    let removed = out.remove(q1);
                    debug_assert!(removed);
                    return Err(err);
                }
            };
            out.pending.retain(|(_, tx)| !tx.is_closed());
            out.pending.push((x1, reply1));
            out.pending.push((x2, reply2));
            (q1, q2)
        };
        self.inner.shared.wake.notify_one();
        let pending = |xid, rx, queued| PendingReply {
            id,
            xid,
            rx,
            deadline,
            queued,
            reads,
            seq,
        };
        Ok((pending(x1, rx1, q1), pending(x2, rx2, q2)))
    }

    pub(super) fn span(&self) -> &Span {
        &self.inner.span
    }

    /// Encodes `msg` into the outbox and wakes the background task.
    /// A `release` skips the outbox size limit.
    fn queue<M: Outgoing>(
        &self,
        msg: &M,
        xid: u32,
        reply: Option<oneshot::Sender<Reply>>,
        release: bool,
    ) -> Result<Queued, Error> {
        self.queue_noted(msg, xid, reply, release, |_| {})
    }

    /// As [`queue`](Self::queue). When the message is queued, `note` gets
    /// the outbox, under the lock that queued it.
    fn queue_noted<M: Outgoing>(
        &self,
        msg: &M,
        xid: u32,
        reply: Option<oneshot::Sender<Reply>>,
        release: bool,
        note: impl FnOnce(&mut Outbox),
    ) -> Result<Queued, Error> {
        let queued = {
            let mut out = self.inner.shared.outbox();
            // Checked while locked: the task clears `pending` after the link closes.
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            let queued = out.push(msg, xid, release)?;
            if let Some(reply) = reply {
                out.pending.retain(|(_, tx)| !tx.is_closed());
                out.pending.push((xid, reply));
            }
            note(&mut out);
            queued
        };
        self.inner.shared.wake.notify_one();
        Ok(queued)
    }

    /// Receives device events: media controls, Siri status, power state,
    /// screen changes and the text events `_tiStarted`, `_tiStopped` and
    /// `_tiC`, which the connect registers.
    /// The text events ([`Event::TextInputStarted`],
    /// [`Event::TextInputStopped`] and [`Event::TextInputChanged`]) carry
    /// no text: read it with [`text`](Self::text) or
    /// [`text_field`](Self::text_field) after the event.
    /// [`Event::SiriEndpoint`] comes only when the device sends the
    /// `_siriEndpoint` request; the connect does not register it, as the
    /// iPhone remote does not.
    /// The [`Event::ScreenChanged`] that answers the fetch during connect is
    /// not sent: it shows the current screen, not a change. Its value is in
    /// [`guide_supported`](Self::guide_supported).
    ///
    /// The receiver gets only events sent after this call. Call it right
    /// after connect to miss as few as possible.
    /// A receiver that reads too slowly misses old events and gets `RecvError::Lagged`.
    /// The receiver closes when the connection closes.
    #[must_use]
    pub fn events(&self) -> broadcast::Receiver<Event> {
        crate::subscribe(&self.inner.events)
    }

    /// True if Siri is on in the device settings.
    /// Read when connecting and updated with [`Event::SiriStatus`].
    /// `None` if the device does not say. Keeps the last value after the
    /// connection closes.
    #[must_use]
    pub fn siri_enabled(&self) -> Option<bool> {
        from_flag(self.inner.shared.siri_enabled.load(Ordering::Relaxed))
    }

    /// What the device plays. Faster than MRP, but has less data, and may not
    /// hold an item that was paused before connecting. If the value is not
    /// known after connect (no answer or an error answer to the now playing
    /// fetch, or an event that could not be read), the first event that can
    /// be read counts as a change, also when the value stays the same. After
    /// the connection closes, the receiver keeps the last value and closes.
    #[must_use]
    pub fn now_playing(&self) -> watch::Receiver<NowPlaying> {
        self.inner.now_playing.clone()
    }

    /// True if [`now_playing`](Self::now_playing) holds data from the device.
    /// An empty value then means that nothing plays.
    #[cfg(feature = "mrp")]
    pub(crate) fn now_playing_known(&self) -> bool {
        self.inner.shared.now_playing_known.load(Ordering::Acquire) == NP_KNOWN
    }

    /// True if the Guide button does something on the current screen.
    /// Read when connecting and updated with [`Event::ScreenChanged`].
    /// `None` if the device did not say. Keeps the last value after the
    /// connection closes.
    #[must_use]
    pub fn guide_supported(&self) -> Option<bool> {
        from_flag(self.inner.shared.guide_supported.load(Ordering::Relaxed))
    }

    /// Media controls that the now playing app supports. Updated with
    /// [`Event::MediaControl`]. In the status form the answer to
    /// `FetchMediaControlStatus` of the connect sets them, so they are
    /// usually set when the connect returns. In the legacy form they come from
    /// `_iMC` events, and the first one can come after
    /// [`connect`](Self::connect) returned: this can be `None` right after
    /// the connect. Call [`events`](Self::events) first, then read this
    /// value, and wait for the event if it is `None`. Not zero while a
    /// player is in front, also when it is paused. With a paused app in the
    /// background and the Home Screen in front, it can stay not zero or be 0,
    /// so a value that is not zero does not mean that a player is in front.
    /// `None` if the device did not say. Keeps the last value after the
    /// connection closes.
    #[must_use]
    pub fn media_controls(&self) -> Option<MediaControlFlags> {
        let v = self.inner.shared.media_controls.load(Ordering::Relaxed);
        (v & MEDIA_KNOWN != 0).then_some(MediaControlFlags(v as u32))
    }

    /// Combined session id.
    #[must_use]
    pub fn session_id(&self) -> u64 {
        self.inner.shared.outbox().session_id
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

    /// Sets the state of a button. The device does not answer
    /// [`HidCommand::Screensaver`], so that event is only queued and `Ok`
    /// means only that.
    ///
    /// A [`HidCommand::Menu`] press ends the Siri session of a
    /// [`Siri`](super::Siri) of this connection, as the Menu and Back keys of
    /// the iPhone remote do: `_siriStop` is sent before the key, and it skips
    /// the outbox size limit. [`Siri::ended`](super::Siri::ended) is then
    /// true. This holds for every call that presses Menu over this
    /// connection, for example [`press`](Self::press),
    /// [`hold`](Self::hold), [`button_down`](Self::button_down) and
    /// [`double_tap`](Self::double_tap). A Menu [`click`](Self::click) ends
    /// it too. When the Menu press then fails, for example with
    /// [`Error::QueueFull`], the session is still ended. A Menu
    /// release does not end it. When the `Siri` already read that its
    /// `_siriStart` was not sent, the Menu press sends no `_siriStop` and
    /// `ended` stays false.
    pub async fn button(&self, command: HidCommand, state: ButtonState) -> Result<(), Error> {
        if command == HidCommand::Menu && state == ButtonState::Down {
            self.end_siri();
        }
        let msg = Hid { command, state };
        if command == HidCommand::Screensaver {
            self.send_event(&msg).await
        } else {
            self.request(&msg).await.map(drop)
        }
    }

    /// Presses a button: a down and an up event. The two events are queued
    /// together, so the device gets both or neither. The up event is not
    /// held back until the down event is answered, and it skips the outbox
    /// size limit. The call then waits for both answers, with one time
    /// limit for both: [`ClientOptions::timeout`] from the call.
    ///
    /// The device gets no event when the call fails with [`Error::Closed`],
    /// [`Error::QueueFull`] or [`Error::SendTimeout`]. After the two events
    /// left the outbox, the result is the first of these that holds:
    ///
    /// 1. The error answer to the down event. The call still waits for the up answer before it
    ///    returns.
    /// 2. The connection closed: [`Error::Disconnected`].
    /// 3. The down event got no answer in time: [`Error::NoAnswer`].
    /// 4. The result of the up event: its error answer, [`Error::NoAnswer`] when it got no answer
    ///    in time, or `Ok`.
    ///
    /// A press counts at most one time toward
    /// [`ClientOptions::max_silent_timeouts`]. When the future is dropped
    /// after its first poll, both events are still sent.
    ///
    /// A [`HidCommand::Screensaver`] press is only queued, as in
    /// [`button_down`](Self::button_down).
    ///
    /// A [`HidCommand::Sleep`] or [`HidCommand::Wake`] press that works sets
    /// or clears the sleep start that [`turn_on`](Self::turn_on) waits for,
    /// as [`turn_off`](Self::turn_off) and `turn_on` do. This press does not
    /// wait: a Wake less than 6 s after the sleep start can be ignored by
    /// the device. Use `turn_on` to wake the device.
    pub async fn press(&self, command: HidCommand) -> Result<(), Error> {
        let sent = tokio::time::Instant::now();
        if command == HidCommand::Menu {
            self.end_siri();
        }
        if let Some((down, up)) = self.queue_press(command)? {
            self.wait_press(down, up).await?;
        }
        self.inner.shared.clicked(command, sent);
        Ok(())
    }

    /// Queues the down and the up event of `command` under one lock of the
    /// outbox, both or neither. The outbox size limit is checked for the
    /// down event, and the up event skips it. Both are requests with the
    /// same time limit, and they count as one silent timeout. The device
    /// does not answer [`HidCommand::Screensaver`], so its two events are
    /// queued without a reply to wait for: `None`.
    ///
    /// The device gets both events or neither. This rule rests on two
    /// facts. The background task sends the outbox as one batch, so the two
    /// events leave the outbox together. And
    /// [`press_timed_out`](Self::press_timed_out) removes both under one
    /// lock. Code that sends the outbox message by message needs a rule for
    /// a down event that was sent while its up event is still queued.
    fn queue_press(
        &self,
        command: HidCommand,
    ) -> Result<Option<(PendingReply, PendingReply)>, Error> {
        let (x1, x2) = (self.next_xid(), self.next_xid());
        let id = <Hid as Outgoing>::ID;
        tracing::trace!(parent: &self.inner.span, id, x1, x2, "press");
        let replies =
            (command != HidCommand::Screensaver).then(|| (oneshot::channel(), oneshot::channel()));
        let reads = self.inner.shared.reads.load(Ordering::Relaxed);
        let seq = self.inner.silent.seq.load(Ordering::Relaxed);
        let deadline = self.deadline();
        let state = |state| Hid { command, state };
        let (q1, q2, replies) = {
            let mut out = self.inner.shared.outbox();
            // Checked while locked: the task clears `pending` after the link closes.
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            let q1 = out.push(&state(ButtonState::Down), x1, false)?;
            let q2 = match out.push(&state(ButtonState::Up), x2, true) {
                Ok(q2) => q2,
                Err(err) => {
                    // The task cannot take the down event while the outbox is locked.
                    let removed = out.remove(q1);
                    debug_assert!(removed);
                    return Err(err);
                }
            };
            let replies = replies.map(|((reply1, rx1), (reply2, rx2))| {
                out.pending.retain(|(_, tx)| !tx.is_closed());
                out.pending.push((x1, reply1));
                out.pending.push((x2, reply2));
                (rx1, rx2)
            });
            (q1, q2, replies)
        };
        self.inner.shared.wake.notify_one();
        let pending = |xid, rx, queued| PendingReply {
            id,
            xid,
            rx,
            deadline,
            queued,
            reads,
            seq,
        };
        Ok(replies.map(|(rx1, rx2)| (pending(x1, rx1, q1), pending(x2, rx2, q2))))
    }

    /// Waits for the answers to the two requests of
    /// [`queue_press`](Self::queue_press), at most until their time limit.
    /// The result is the first of these that holds:
    ///
    /// 1. The error answer to the down request. It is returned after the wait for the up answer.
    /// 2. The connection closed: [`Error::Closed`] if the two requests were still in the outbox,
    ///    else [`Error::Disconnected`].
    /// 3. The down request got no answer in time: the error of
    ///    [`press_timed_out`](Self::press_timed_out).
    /// 4. The result of the up request, with the same error when it got no answer in time.
    ///
    /// The device gets both events or neither. This rule rests on the
    /// outbox being sent as one batch and on the one lock for both removes,
    /// see [`queue_press`](Self::queue_press).
    async fn wait_press(&self, mut down: PendingReply, mut up: PendingReply) -> Result<(), Error> {
        let deadline = down.deadline;
        let pressed = match tokio::time::timeout_at(deadline, &mut down.rx).await {
            Ok(Ok(reply)) => self.reply_read(&down, reply),
            // The task has ended and takes nothing more from the outbox, so
            // the up request is in the outbox exactly when the down request is.
            Ok(Err(_)) => return Err(self.reply_closed(&down)),
            Err(_) => return Err(self.press_timed_out(&down, &up)),
        };
        let released = tokio::time::timeout_at(deadline, &mut up.rx).await;
        // The error answer to the down request comes first.
        pressed?;
        match released {
            Ok(Ok(reply)) => self.reply_read(&up, reply),
            Ok(Err(_)) => Err(self.reply_closed(&up)),
            Err(_) => Err(self.press_timed_out(&down, &up)),
        }
    }

    /// The time limit of the two requests of a press passed. Takes the lock
    /// of the outbox one time and removes both requests under it. They are
    /// in the same batch, so one check decides both. Both removed:
    /// [`Error::SendTimeout`], and the device gets no event of the key.
    /// Else the task has taken both: [`Error::NoAnswer`], and the timeout
    /// counts one time toward [`ClientOptions::max_silent_timeouts`].
    ///
    /// With one lock for each remove, the task could take the batch
    /// between the two, and the device would get one event without the
    /// other.
    fn press_timed_out(&self, down: &PendingReply, up: &PendingReply) -> Error {
        let removed = {
            let mut out = self.inner.shared.outbox();
            let removed = out.remove(up.queued);
            let down_removed = out.remove(down.queued);
            debug_assert_eq!(removed, down_removed);
            removed
        };
        let (id, x1, x2) = (down.id, down.xid, up.xid);
        tracing::debug!(parent: &self.inner.span, id, x1, x2, removed, "press timed out");
        if removed {
            // Never sent, so it does not show that the device stopped answering.
            return Error::SendTimeout(id);
        }
        self.timed_out(down.reads, down.seq);
        Error::NoAnswer(id)
    }

    /// Clicks a button with one message: `_hidC` with `_hBtS` 0. The device
    /// makes the key down and the key up from it, so no release is sent,
    /// also when the call fails or its future is dropped. Fails as
    /// [`request`](Self::request) does.
    ///
    /// The device does not answer [`HidCommand::Screensaver`], so that click
    /// is only queued and `Ok` means only that.
    ///
    /// A [`HidCommand::Menu`] click ends the Siri session of a
    /// [`Siri`](super::Siri) of this connection, as a Menu press does, see
    /// [`button`](Self::button): `_siriStop` is sent before the click, also
    /// when the click then fails.
    ///
    /// A [`HidCommand::Sleep`] or [`HidCommand::Wake`] click that works sets
    /// or clears the sleep start that [`turn_on`](Self::turn_on) waits for,
    /// as a [`press`](Self::press) of that key does. A click that fails
    /// changes nothing.
    pub async fn click(&self, command: HidCommand) -> Result<(), Error> {
        let sent = tokio::time::Instant::now();
        if command == HidCommand::Menu {
            self.end_siri();
        }
        let msg = HidClick { command };
        if command == HidCommand::Screensaver {
            self.send_event(&msg).await?;
        } else {
            self.request(&msg).await?;
        }
        self.inner.shared.clicked(command, sent);
        Ok(())
    }

    /// Presses a button and keeps it down until the returned
    /// [`ButtonHold`] is released or dropped. If the press was not sent
    /// ([`Error::is_not_sent`]), no release is sent either. If the returned
    /// future is dropped, or the press fails after it may have been sent,
    /// the release is queued.
    ///
    /// The device does not answer a [`HidCommand::Screensaver`] press, so
    /// that press is only queued and `Ok` means only that.
    pub async fn button_down(&self, command: HidCommand) -> Result<ButtonHold, Error> {
        let mut hold = ButtonHold {
            client: self.clone(),
            command,
            armed: true,
        };
        if let Err(err) = self.button(command, ButtonState::Down).await {
            if err.is_not_sent() {
                hold.armed = false;
            }
            return Err(err);
        }
        Ok(hold)
    }

    /// Presses a button two times fast. [`HidCommand::Home`] opens the app switcher.
    ///
    /// All events are sent before waiting for answers, so the device sees a double tap.
    /// [`HidCommand::Screensaver`] events are only queued, as in [`button`](Self::button).
    /// When it fails, some of the 4 messages can still be sent, also with an
    /// error where [`Error::is_not_sent`] is true. When it fails or its
    /// future is dropped, a release is queued, unless the first down event
    /// was not sent.
    pub async fn double_tap(&self, command: HidCommand) -> Result<(), Error> {
        let mut held = ButtonHold {
            client: self.clone(),
            command,
            armed: true,
        };
        // Each error says if it comes from the first press.
        let event = |state: ButtonState, first: bool| async move {
            self.button(command, state)
                .await
                .map_err(|err| (err, first))
        };
        // `try_join!` polls in order, and each request is queued on its first poll.
        let result = tokio::try_join!(
            event(ButtonState::Down, true),
            event(ButtonState::Up, false),
            event(ButtonState::Down, false),
            event(ButtonState::Up, false),
        );
        match result {
            Ok(_) => {
                held.armed = false;
                Ok(())
            }
            Err((err, first)) => {
                // No release without a press.
                held.armed = !(first && err.is_not_sent());
                Err(err)
            }
        }
    }

    /// Holds a button for `duration`. The button is released also if the
    /// returned future is dropped. A [`HidCommand::Screensaver`] press is
    /// only queued, as in [`button_down`](Self::button_down).
    pub async fn hold(&self, command: HidCommand, duration: Duration) -> Result<(), Error> {
        let held = self.button_down(command).await?;
        tokio::time::sleep(duration).await;
        held.release().await
    }

    /// Sends a media control command. A `SkipBy` value that is not finite
    /// or a `SetVolume` value of NaN gives [`Error::InvalidArgument`]. A
    /// `SetVolume` value is limited to 0.0 to 1.0, as in
    /// [`set_volume`](Self::set_volume).
    /// The answer is dropped, so `GetVolume` and `GetCaptionSettings` only
    /// check that the device answers. Read the volume with
    /// [`volume`](Self::volume).
    /// `SetCaptionSettings` is command 13, with its setting as an integer in
    /// `MediaCaptionSetting` or `_mcs`. tvOS 27.3 answers it with the
    /// setting `Toggle` and does nothing; see
    /// [`toggle_captions`](Self::toggle_captions).
    ///
    /// The command is sent in the media control form of the connection, see
    /// [`connect`](Self::connect): as `MediaControlCommand` in the status
    /// form and as `_mcc` in the legacy form. A command that fails is not
    /// sent again in the other form.
    pub async fn media(&self, command: MediaControl) -> Result<(), Error> {
        let command = match command {
            MediaControl::SkipBy(seconds) => {
                MediaControl::SkipBy(crate::finite(seconds, Argument::Seconds)?)
            }
            MediaControl::SetVolume(volume) => {
                if volume.is_nan() {
                    return Err(Error::InvalidArgument(Argument::Volume));
                }
                // `+ 0.0` turns -0.0 into 0.0.
                MediaControl::SetVolume(volume.clamp(0.0, 1.0) + 0.0)
            }
            other => other,
        };
        self.media_request(command).await.map(drop)
    }

    /// Turns the captions of the playing item on or off, as the captions
    /// button of the iPhone remote does.
    ///
    /// What is sent depends on the source version (`_sv`) that the device
    /// gave at connect:
    ///
    /// - "600.20" or later, none, or one that cannot be read: the request `ToggleCaptions` with the
    ///   other state than `captions_enabled` of [`now_playing`](Self::now_playing). When that value
    ///   is `None`, the call fails with [`Error::CaptionsUnknown`] and sends nothing.
    /// - Older: media control command 13 with the setting [`CaptionSetting::Toggle`], through
    ///   [`media`](Self::media), also when `captions_enabled` is `None`. This form was not tested
    ///   on a device.
    ///
    /// The call does not change `captions_enabled`. The value changes when
    /// the device sends the next now playing event; tvOS 27.3 sends it about
    /// 0.6 s after the answer. A second call before that event sends the
    /// same state again, and tvOS 27.3 then changes nothing, because it
    /// follows the state in the request.
    ///
    /// `Ok` does not mean that captions changed. On the Home Screen of
    /// tvOS 27.3, with the last caption state still kept, the device
    /// answers and does nothing.
    ///
    /// Fails at once with [`Error::Closed`] when the connection is closed,
    /// else as [`request`](Self::request). A call that fails is not sent
    /// again in the other form. The subtitle calls of MRP, for example
    /// `mrp::Client::disable_subtitles`, use another protocol and can differ
    /// per app.
    pub async fn toggle_captions(&self) -> Result<(), Error> {
        if !self.inner.link.is_open() {
            return Err(Error::Closed);
        }
        if !self
            .inner
            .shared
            .has_toggle_captions
            .load(Ordering::Relaxed)
        {
            let command = MediaControl::SetCaptionSettings(CaptionSetting::Toggle);
            return self.media(command).await;
        }
        let enabled = self.inner.now_playing.borrow().captions_enabled;
        let enabled = enabled.ok_or(Error::CaptionsUnknown)?;
        self.request(&ToggleCaptions { enabled: !enabled })
            .await
            .map(drop)
    }

    /// Sends `command` in the media control form of the connection, as
    /// `MediaControlCommand` in the status form and as `_mcc` in the legacy
    /// form, and returns the raw response payload.
    async fn media_request(&self, command: MediaControl) -> Result<Bytes, Error> {
        if self.inner.shared.media_form.load(Ordering::Relaxed) == FORM_STATUS {
            self.request(&MediaControlCommand(command)).await
        } else {
            self.request(&command).await
        }
    }

    /// Returns the volume from 0.0 to 1.0. A device value outside that range
    /// is limited to it. Fails with [`Error::Companion`] if the reply has no
    /// volume, or a volume that is not finite or too large for f32.
    ///
    /// Sends `GetVolume` in the media control form of the connection, see
    /// [`media`](Self::media). The answer has the volume in
    /// `MessageKeyVolume` or in `_vol`.
    pub async fn volume(&self) -> Result<f32, Error> {
        let reply = self.media_request(MediaControl::GetVolume).await?;
        let msg = Message::decode(&reply)?;
        let volume = message::volume_response(&msg)?;
        #[allow(
            clippy::cast_possible_truncation,
            reason = "volume is 0.0 to 1.0, so `f32` is exact enough"
        )]
        let volume = volume as f32;
        // A finite f64 can be too large for f32.
        if !volume.is_finite() {
            // The key that `volume_response` read.
            let key = if msg.field("MessageKeyVolume").is_some() {
                "MessageKeyVolume"
            } else {
                "_vol"
            };
            return Err(ratv_companion::Error::InvalidField(key).into());
        }
        // `+ 0.0` turns -0.0 into 0.0.
        Ok(volume.clamp(0.0, 1.0) + 0.0)
    }

    /// Sets the volume from 0.0 to 1.0. NaN gives [`Error::InvalidArgument`];
    /// other values are limited to 0.0 to 1.0.
    ///
    /// Sends `SetVolume` in the media control form of the connection, see
    /// [`media`](Self::media).
    pub async fn set_volume(&self, volume: f32) -> Result<(), Error> {
        let volume = crate::volume_level(volume)?;
        self.media(MediaControl::SetVolume(f64::from(volume))).await
    }

    /// Launches an app by bundle id.
    ///
    /// Sends the request `LaunchApp`, as the iPhone remote of iOS 27.3.1
    /// does. The bundle id is sent as given, also when it is empty.
    ///
    /// `Ok` means that the device took the request, not that an app opened:
    /// tvOS 27.3 answers `LaunchApp` without an error also for an app that it
    /// does not have, and then opens nothing. A caller can check the bundle
    /// id with [`apps`](Self::apps) first.
    ///
    /// When the device answers that it has no handler for `LaunchApp`
    /// (error 58822), the call sends the legacy request `_launchApp` and
    /// returns its result, and later calls on this connection send only
    /// `_launchApp`. tvOS 27.3 answers `_launchApp` for an app that it does
    /// not have with the error code 4 of
    /// `FBSOpenApplicationServiceErrorDomain`, so after the fallback an
    /// unknown app can give a device error. For an installed app, tvOS 27.3
    /// answers `_launchApp` after about 1 s and `LaunchApp` after a few ms.
    ///
    /// Any other failure of `LaunchApp` is returned, and `_launchApp` is not
    /// sent. When the call fails after the fallback,
    /// [`Error::is_not_sent`] tells only about `_launchApp`: `LaunchApp`
    /// was sent.
    pub async fn launch_app(&self, bundle_id: &str) -> Result<(), Error> {
        let legacy = &self.inner.launch_legacy;
        if !legacy.load(Ordering::Relaxed) {
            match self.request(&LaunchAppById(bundle_id)).await {
                Err(Error::Companion(ratv_companion::Error::Device {
                    code: NO_HANDLER, ..
                })) => legacy.store(true, Ordering::Relaxed),
                result => return result.map(drop),
            }
        }
        self.request(&LaunchApp::BundleId(bundle_id))
            .await
            .map(drop)
    }

    /// Opens a URL in the app that handles it.
    pub async fn open_url(&self, url: &str) -> Result<(), Error> {
        self.request(&LaunchApp::Url(url)).await.map(drop)
    }

    /// Lists installed apps. Each [`App`] has its bundle id and its name;
    /// `image`, `app_type` and `genre` are `None`. See
    /// [`app_details`](Self::app_details) for them.
    pub async fn apps(&self) -> Result<Vec<App>, Error> {
        let reply = self.request(&FetchApps).await?;
        Ok(message::apps_response(&Message::decode(&reply)?)?)
    }

    /// The app at `index` with its image, type and genre, and the number of
    /// apps of the device.
    ///
    /// Sends one `FetchLaunchableApplicationsEvent` request with the keys of
    /// the iPhone remote of iOS 27.3.1, for one app. One call reads one app,
    /// so that the answer holds one image: tvOS 27.3 answered a request for
    /// 16 apps with 1.39 MB, more than the largest frame that the library
    /// accepts (1 MiB).
    ///
    /// - [`AppDetails::app`] is `None` when the device has no app at `index`, which is the case for
    ///   each index from [`AppDetails::total`] on.
    /// - The index is not the place of the app in the result of [`apps`](Self::apps). The bundle id
    ///   of an index is known only from the answer.
    /// - The library keeps no app data. When the app list of the device changes between two calls,
    ///   an index can give another app, so match apps by bundle id.
    /// - The icon of one known app needs a walk over the indexes until the bundle id matches, and
    ///   each step transfers one image. A caller that shows icons keeps its own map of bundle id to
    ///   image.
    ///
    /// ```no_run
    /// # async fn run(client: ratv::companion::Client) -> Result<(), ratv::Error> {
    /// let mut index = 0;
    /// loop {
    ///     let details = client.app_details(index).await?;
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
    /// Fails as [`request`](Self::request) does, and with a Companion error
    /// for a missing or wrong field when the answer cannot be read. A device
    /// that answers without `AppInfos`, as for [`apps`](Self::apps), gives
    /// such an error that names `AppInfos`; `apps` still works then. An
    /// answer above the frame limit closes the connection: the call fails
    /// with [`Error::Disconnected`], and [`closed`](Self::closed) gives an
    /// error where [`Error::is_too_large`] is true.
    pub async fn app_details(&self, index: u32) -> Result<AppDetails, Error> {
        let reply = self.request(&FetchAppDetails { index }).await?;
        Ok(message::app_details_response(&Message::decode(&reply)?)?)
    }

    /// User accounts that can be switched to.
    pub async fn accounts(&self) -> Result<Vec<Account>, Error> {
        let reply = self.request(&FetchAccounts).await?;
        Ok(message::accounts_response(&Message::decode(&reply)?)?)
    }

    /// Switches to the user account with `id`. Ids are in [`accounts`](Self::accounts).
    pub async fn switch_account(&self, id: &str) -> Result<(), Error> {
        self.request(&SwitchAccount(id)).await.map(drop)
    }

    /// Returns the power state.
    pub async fn power_state(&self) -> Result<AttentionState, Error> {
        let reply = self.request(&FetchAttentionState).await?;
        let state = message::attention_response(&Message::decode(&reply)?)?;
        self.inner.shared.power_fetched(state);
        Ok(state)
    }

    /// Asks the device to send its media control flags and now playing
    /// again. Use it to check that the connection still works, for example
    /// after the host was asleep. Unless the device answered with an error,
    /// [`now_playing`](Self::now_playing) has the answer when this returns.
    /// The device may not send a paused item; then the value stays as it was.
    /// The flags come as an [`Event::MediaControl`]. This call asks for
    /// them first, so they are usually set when it returns, but it does not
    /// wait for them.
    ///
    /// The flags request has the media control form of the connection, see
    /// [`connect`](Self::connect): `FetchMediaControlStatus` in the status
    /// form, and the `_iMC` registration in the legacy form. If the device
    /// does not answer it, or answers `FetchMediaControlStatus` with an
    /// error, the flags stay as they were and this call does not fail.
    ///
    /// The values are what the device reports. They do not show whether the
    /// Home Screen is in front, see [`media_controls`](Self::media_controls).
    ///
    /// Fails like [`request`](Self::request), for example with
    /// [`Error::Closed`] or [`Error::NoAnswer`].
    /// An error answer to the fetch counts as success, because the device
    /// answered.
    ///
    /// Some devices, for example with an older tvOS version, do not answer
    /// the now playing fetch. If that fetch got no answer in time during
    /// connect, this call does not send it. It asks for the power state to
    /// check the connection, and [`now_playing`](Self::now_playing) stays as
    /// it was. The answer sets [`last_power_state`](Self::last_power_state)
    /// as a [`power_state`](Self::power_state) answer does. If the power
    /// state fetch of the connect got no answer either, this call only asks
    /// for the flags and does not check the connection,
    /// see [`refresh_checks_connection`](Self::refresh_checks_connection).
    /// The flags are then usually not set when it returns.
    /// An answer that came after the time limit of the connect step counts
    /// as no answer. That limit is [`ClientOptions::stall_timeout`] on the
    /// first connect try if it is used, else
    /// [`ClientOptions::connect_timeout`] (or `timeout`). The choice holds
    /// until the next connect.
    pub async fn refresh(&self) -> Result<(), Error> {
        if self.inner.shared.media_form.load(Ordering::Relaxed) == FORM_STATUS {
            self.queue_media_fetch()?;
        } else {
            self.register(event::MEDIA_CONTROL)?;
        }
        let result = match self.inner.shared.refresh_probe.load(Ordering::Relaxed) {
            PROBE_NOW_PLAYING => self.request(&FetchNowPlaying).await.map(drop),
            PROBE_POWER => self.request(&FetchAttentionState).await.map(|reply| {
                self.inner
                    .shared
                    .power_answered(Ok(reply), &self.inner.span);
            }),
            _ => return Ok(()),
        };
        match result {
            Err(err) if err.is_rejected() => Ok(()),
            result => result,
        }
    }

    /// True if [`refresh`](Self::refresh) waits for an answer from the
    /// device, so it fails when the device does not answer. False if the
    /// device answered neither the now playing fetch nor the power state
    /// fetch in time during connect. Does not change after the connect.
    #[must_use]
    pub fn refresh_checks_connection(&self) -> bool {
        self.inner.shared.refresh_probe.load(Ordering::Relaxed) != PROBE_NONE
    }

    /// Last known power state, without a request. Read when connecting and
    /// updated with each [`Event::SystemStatus`], also an unknown one. A
    /// fetch answer, from the connect, from [`refresh`](Self::refresh) or from
    /// [`power_state`](Self::power_state), sets it only while there was no
    /// event and no known fetch answer, for example when the fetch during
    /// connect failed. A fetch answer that is [`AttentionState::Unknown`] is
    /// not stored, so a later answer can still set it. An unknown state from
    /// an event counts as set.
    /// `AppleTv::play_pause` sets it to [`AttentionState::Awake`] when it
    /// wakes the device from the screensaver, until the device sends a state.
    /// [`AttentionState::Unknown`] if the device did not say. Keeps the last
    /// value after the connection closes.
    #[must_use]
    pub fn last_power_state(&self) -> AttentionState {
        attention_from(self.inner.shared.attention.load(Ordering::Relaxed))
    }

    /// Claims the wake from the screensaver before the key press: if the
    /// last state is the screensaver, it reads as awake from here on and this
    /// returns true. Only one of several calls at the same time gets true. A
    /// newer state from the device replaces the claim. If the device sends
    /// the screensaver state again while a wake fails, a later claim works
    /// again, so Menu can be pressed again.
    #[cfg(feature = "mrp")]
    pub(crate) fn claim_wake(&self) -> bool {
        let screensaver = attention_code(AttentionState::Screensaver);
        let flag = &self.inner.shared.attention;
        flag.compare_exchange(screensaver, WOKE, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    }

    /// Gives back a claim from [`claim_wake`](Self::claim_wake) when the key
    /// press failed or was dropped before its answer. Does nothing if the
    /// device sent a state since, unless a later claim was made after that
    /// state.
    #[cfg(feature = "mrp")]
    pub(crate) fn undo_wake(&self) {
        let screensaver = attention_code(AttentionState::Screensaver);
        let flag = &self.inner.shared.attention;
        let _ = flag.compare_exchange(WOKE, screensaver, Ordering::Relaxed, Ordering::Relaxed);
    }

    /// The whole text of the focused text field: the text before the
    /// cursor, followed by the text after it. `None` if no text field has
    /// focus.
    ///
    /// This is the text that the device reports. On tvOS 27.3, the Search
    /// screen of the TV app sometimes reported old text right after the
    /// screen was opened, while the screen showed other text.
    ///
    /// The library keeps the text field from what the device sends, so
    /// this sends no request. Only while the text session is not started
    /// (the device did not answer the `_tiStart` of the connect in time
    /// without an error), the call waits for the `_tiStart` that waits for
    /// its answer, or sends one, at most the timeout. This holds for all
    /// text calls, which can run at the same time.
    ///
    /// Fails with [`Error::Closed`] on a closed connection; with the error
    /// answer of the device, [`Error::NoAnswer`], [`Error::SendTimeout`],
    /// [`Error::QueueFull`] or [`Error::Disconnected`] when the text
    /// session could not be started; and with [`Error::Companion`] while
    /// the last text field data of the device could not be read.
    pub async fn text(&self) -> Result<Option<String>, Error> {
        self.with_text(|state| {
            Ok(state.kept.field()?.map(|kept| {
                let field = &kept.field;
                let mut text =
                    String::with_capacity(field.text_before.len() + field.text_after.len());
                text.push_str(&field.text_before);
                text.push_str(&field.text_after);
                text
            }))
        })
        .await
    }

    /// The focused text field: the text before and after the cursor, the
    /// title and the secure flag. `None` if no text field has focus. Sends
    /// no request, and waits and fails as [`text`](Self::text) does.
    pub async fn text_field(&self) -> Result<Option<TextField>, Error> {
        self.with_text(|state| Ok(state.kept.field()?.map(|kept| kept.field.clone())))
            .await
    }

    /// Replaces the text of the focused text field, with one `_tiC` event
    /// that deletes the text that the library keeps for the field and
    /// inserts `text`. `Ok` means that the event was queued; the device
    /// does not answer it. Sends nothing when the field is empty and
    /// `text` is empty.
    ///
    /// Fails with [`Error::NoTextField`] if no text field has focus, and
    /// else as [`text`](Self::text) does. If the event cannot be queued,
    /// for example with text that is too large ([`Error::is_too_large`])
    /// or with a full outbox ([`Error::QueueFull`]), nothing is sent and
    /// the old text stays.
    pub async fn set_text(&self, text: &str) -> Result<(), Error> {
        self.change_text(TextChange::Set(text)).await
    }

    /// Adds text at the cursor of the focused text field, with one `_tiC`
    /// event. `Ok` means that the event was queued. Sends nothing for an
    /// empty `text`.
    ///
    /// Fails with [`Error::NoTextField`] if no text field has focus, and
    /// else as [`set_text`](Self::set_text) does. Fails with an error
    /// where [`Error::is_too_large`] is true, and sends nothing, when the
    /// text of the field would be larger than the largest Companion
    /// message.
    pub async fn append_text(&self, text: &str) -> Result<(), Error> {
        self.change_text(TextChange::Append(text)).await
    }

    /// Removes all text of the focused text field, with one `_tiC` event
    /// that deletes the text that the library keeps for the field. `Ok`
    /// means that the event was queued. Sends nothing when the field is
    /// empty.
    ///
    /// Fails with [`Error::NoTextField`] if no text field has focus, and
    /// else as [`set_text`](Self::set_text) does.
    pub async fn clear_text(&self) -> Result<(), Error> {
        self.change_text(TextChange::Clear).await
    }

    /// Deletes `count` characters before the cursor of the focused text
    /// field, with one `_tiC` event. A character is one grapheme cluster
    /// (Unicode UAX #29), what a user sees as one character, as the Apple
    /// TV counts it. A count above the number of characters before the
    /// cursor deletes all of them. Text after the cursor stays. `Ok` means
    /// that the event was queued. Sends nothing for a count of 0 and when
    /// no text is before the cursor.
    ///
    /// In some tvOS fields (seen in the password dialog of Settings on tvOS
    /// 27.3), a delete of an emoji or of a combined character removes only
    /// a part of it. The text that the library keeps then differs from the
    /// field. Plain letters and digits are not affected.
    ///
    /// Fails with [`Error::NoTextField`] if no text field has focus, and
    /// else as [`set_text`](Self::set_text) does.
    pub async fn delete_text(&self, count: u32) -> Result<(), Error> {
        self.change_text(TextChange::Delete(count)).await
    }

    /// Sends one touch event. `x` and `y` range from 0.0 to 1.0. Other values
    /// are limited to this range, and NaN is 0.0. The position is cut to
    /// whole units of the touch area of 1000 by 1000.
    /// The device does not answer, so `Ok` only means that the message was queued.
    ///
    /// The call keeps no state. A stroke is [`TouchPhase::Began`], then
    /// [`TouchPhase::Moved`] for each move, then [`TouchPhase::Ended`]. The
    /// caller must send the release: no other code lifts the finger of this
    /// call. A release ([`TouchPhase::Ended`] or [`TouchPhase::Canceled`])
    /// does not skip the outbox size limit, so it can fail with
    /// [`Error::QueueFull`].
    ///
    /// Touch calls at the same time mix their events, see
    /// [`swipe_direction`](Self::swipe_direction).
    pub async fn touch(&self, x: f64, y: f64, phase: TouchPhase) -> Result<(), Error> {
        let msg = Self::touch_event(touch::units(x), touch::units(y), phase);
        self.send_event(&msg).await
    }

    /// Touch event at a point in units of the touch area, with the time of
    /// the touch clock.
    fn touch_event(x: u16, y: u16, phase: TouchPhase) -> Touch {
        Touch {
            timestamp_ns: touch::clock_ns(),
            finger: 1,
            x,
            y,
            phase,
        }
    }

    /// Queues a touch event of a swipe. Its release skips the outbox limit.
    fn queue_touch(
        &self,
        x: u16,
        y: u16,
        phase: TouchPhase,
    ) -> std::future::Ready<Result<(), Error>> {
        let msg = Self::touch_event(x, y, phase);
        std::future::ready(self.queue_event(&msg, phase == TouchPhase::Ended))
    }

    /// Lifts the finger of a swipe at a point. Skips the outbox limit.
    fn lift_touch(&self, x: u16, y: u16) {
        let up = Self::touch_event(x, y, TouchPhase::Ended);
        let _ = self.queue_event(&up, true);
    }

    /// Swipes from `from` to `to` in about `duration`. Coordinates range from 0.0 to 1.0.
    /// Each sent point is limited to this range, and NaN is sent as 0.0.
    /// The finger moves every 16 ms and rests 16 ms at `to` before its
    /// release, so it is still when it lifts.
    /// The finger is lifted also if the returned future is dropped.
    /// The device does not answer, so `Ok` only means that the touch events were queued.
    pub async fn swipe(
        &self,
        from: (f64, f64),
        to: (f64, f64),
        duration: Duration,
    ) -> Result<(), Error> {
        let send = |x, y, phase| self.queue_touch(x, y, phase);
        let lift = |x, y| self.lift_touch(x, y);
        touch::swipe(from, to, duration, send, lift).await
    }

    /// Swipes toward `direction` as the iPhone remote does: in strokes that
    /// each start at the start point of the direction.
    /// The finger is lifted also if the returned future is dropped.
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
    /// - Two touch calls at the same time ([`touch`](Self::touch), `swipe`, `swipe_direction`),
    ///   also on clones, mix their events: the connection has one finger.
    ///
    /// ```no_run
    /// # async fn run(client: ratv::companion::Client) -> Result<(), ratv::Error> {
    /// use std::time::Duration;
    ///
    /// use ratv::companion::SwipeDirection;
    ///
    /// // One stroke to the left, over 0.6 of the touch area.
    /// client
    ///     .swipe_direction(SwipeDirection::Left, 0.6, Duration::from_millis(200))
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
        let send = |x, y, phase| self.queue_touch(x, y, phase);
        let lift = |x, y| self.lift_touch(x, y);
        touch::swipe_direction(direction, distance, duration, send, lift).await
    }

    /// Presses Select, as a tap on the touch area of the iPhone remote does:
    /// a Select key down and up. Sends no touch event.
    /// The same as [`press`](Self::press) of [`HidCommand::Select`], with
    /// its result and errors: `Ok` means that the device answered both key
    /// events.
    ///
    /// For a touch at a point, use two [`touch`](Self::touch) calls:
    /// [`TouchPhase::Began`], then [`TouchPhase::Ended`].
    ///
    /// ```no_run
    /// # async fn run(client: ratv::companion::Client) -> Result<(), ratv::Error> {
    /// use ratv::companion::TouchPhase;
    ///
    /// // Select down and up.
    /// client.tap().await?;
    ///
    /// // A touch at the center of the touch area.
    /// client.touch(0.5, 0.5, TouchPhase::Began).await?;
    /// client.touch(0.5, 0.5, TouchPhase::Ended).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn tap(&self) -> Result<(), Error> {
        self.press(HidCommand::Select).await
    }

    /// Wakes the device.
    ///
    /// tvOS 27 ignores a Wake that comes less than about 5 s after the device
    /// starts to sleep. So this waits until 6 s have passed since the sleep
    /// started, then sends the Wake. It can take up to 6 s. The sleep start is
    /// the time of the first [`turn_off`](Self::turn_off),
    /// [`press`](Self::press) or [`click`](Self::click) of
    /// [`HidCommand::Sleep`] that succeeded, or asleep power state event,
    /// whichever came first. This event also comes for a sleep from another
    /// remote. An awake, screensaver or idle event, or a `turn_on`, `press`
    /// or `click` of [`HidCommand::Wake`] that succeeded and was sent 6 s or
    /// more after the start, clears the sleep start. Other
    /// button calls, such as [`hold`](Self::hold) and
    /// [`double_tap`](Self::double_tap), do not change it. A sleep that
    /// started before this connection was made is not known. Fails at once
    /// with [`Error::Closed`] when the connection is closed.
    ///
    /// tvOS 27.3 sometimes ignores a Wake that comes later too, for example
    /// when the sleep started right after a wake. So when the last power
    /// state is asleep at the Wake, a task presses Wake again every 10 s
    /// while the state still reads asleep, at most 3 times. It stops at an
    /// awake, screensaver or idle event, at a Sleep press or click that
    /// succeeded, at the next `turn_on` (also one that fails or is dropped at
    /// its Wake), when one of its presses fails, when
    /// the connection closes and when all clones are dropped. A sleep by
    /// another call, for example [`hold`](Self::hold) of Sleep, does not stop
    /// it. It needs a Tokio runtime, as the connect does.
    ///
    /// `Ok` does not mean that the device woke: watch
    /// [`last_power_state`](Self::last_power_state) or
    /// [`Event::SystemStatus`]. Commands sent after it work,
    /// also before [`power_state`](Self::power_state) returns `Awake`, which
    /// takes about 5 s.
    pub async fn turn_on(&self) -> Result<(), Error> {
        if !self.inner.link.is_open() {
            return Err(Error::Closed);
        }
        let shared = &self.inner.shared;
        if let Some(wait) = shared.wake_wait() {
            tracing::debug!(parent: &self.inner.span, ?wait, "waiting before Wake");
            tokio::time::sleep(wait).await;
        }
        // Taken after the wait: an event that came during the wait is older
        // than the Wake and does not end its task.
        let epoch = shared
            .wake_epoch
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        // The press clears the sleep start. The awake event comes later, so
        // a `turn_off` right after this starts a new sleep.
        self.press(HidCommand::Wake).await?;
        if self.last_power_state() == AttentionState::Asleep {
            tokio::spawn(wake_again(Arc::downgrade(&self.inner), epoch));
        }
        Ok(())
    }

    /// Puts the device to sleep.
    pub async fn turn_off(&self) -> Result<(), Error> {
        // The press stores the sleep start. The asleep event comes later, so
        // a `turn_on` right after this must know already. A known sleep start
        // is kept: the device has slept since then.
        self.press(HidCommand::Sleep).await
    }

    /// Stops the session and closes the connection of all clones. Always
    /// returns `Ok`, at once when the connection is already closed.
    ///
    /// Sends the close messages of the iPhone remote of iOS 27.3.1, with no
    /// wait between them: `TVRCSessionStop`; one `_interest` event that
    /// removes each of the registrations `SupportedActions`,
    /// `NowPlayingInfo`, `SiriStatus` and `MediaControlStatus`, and `_iMC`
    /// when the device did not answer `FetchMediaControlStatus` without an
    /// error during connect; one that removes each of
    /// the text registrations `_tiStarted`, `_tiStopped` and `_tiC`, when
    /// the connect queued them; `_tiStop` when the newest
    /// `_tiStart` that finished got an answer without an error in time; and
    /// `_touchStop` when the connect got a touch id. Then it waits for their
    /// answers, at most 2 s, sends `_sessionStop` and waits for its answer.
    /// All waits end at the timeout from the call. The close messages skip
    /// the outbox size limit, and they are sent once for a connection: a
    /// call while another one runs sends nothing and returns when the
    /// connection is closed.
    ///
    /// A device error, no answer, or a connection that closes while a close
    /// request waits is ignored: the device ends the session itself when
    /// the app changes or it goes to sleep, and the connection closes
    /// anyway. These timeouts do not count toward
    /// [`ClientOptions::max_silent_timeouts`]. A close request that is not
    /// sent in time stays queued and is sent if the device reads before the
    /// close. When this future is dropped, the close messages that are not
    /// queued yet are queued at once, `_sessionStop` last, and the
    /// connection closes.
    ///
    /// After `_sessionStop`, the rest of the outbox is sent. Then the write
    /// side is shut down, and the data that comes is read until the device
    /// closes (at most 1 s), so the device reads all that was sent.
    ///
    /// When the device does not read, this can take about the timeout plus
    /// one or two write limits ([`ClientOptions::write_timeout`]) plus 1 s.
    /// Calls on other clones while this runs can return `Ok` but not be sent.
    pub async fn close(&self) -> Result<(), Error> {
        let inner = &*self.inner;
        if !inner.link.is_open() {
            return Ok(());
        }
        let deadline = self.deadline();
        let waits = {
            let mut out = inner.shared.outbox();
            (out.stop == Stop::None).then(|| inner.queue_stops(&mut out, true))
        };
        let Some(waits) = waits else {
            // Another `close` queued the close requests. A running one ends
            // within its timeout; a dropped one queued the rest. One that is
            // held without a poll ends nothing, so at this deadline this
            // call does what a dropped `close` does.
            if tokio::time::timeout_at(deadline, inner.link.closed())
                .await
                .is_err()
            {
                drop(CloseOnDrop(inner));
                inner.link.closed().await;
            }
            return Ok(());
        };
        inner.shared.wake.notify_one();
        // Queues the rest and closes, also when this future is dropped
        // during a wait.
        let close = CloseOnDrop(inner);
        let first = deadline.min(deadline_after(STOP_WAIT));
        for wait in waits {
            inner.stop_answered(wait, first).await;
        }
        let wait = inner.queue_session_stop(&mut inner.shared.outbox(), true);
        inner.shared.wake.notify_one();
        inner.stop_answered(wait, deadline).await;
        drop(close);
        inner.link.closed().await;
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
    command: HidCommand,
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
            .field("command", &self.command)
            .field("armed", &self.armed)
            .finish_non_exhaustive()
    }
}

impl ButtonHold {
    /// The held button.
    #[must_use]
    pub const fn command(&self) -> HidCommand {
        self.command
    }

    /// Releases the button. If the release was not sent in time
    /// ([`Error::SendTimeout`]), it is queued again without waiting for the
    /// answer. Fails with [`Error::Closed`] if the connection closed, and
    /// with the other errors of [`Client::request`].
    /// A [`HidCommand::Screensaver`] release is only queued, as the device
    /// does not answer that button.
    pub async fn release(mut self) -> Result<(), Error> {
        self.armed = false;
        let up = Hid {
            command: self.command,
            state: ButtonState::Up,
        };
        if self.command == HidCommand::Screensaver {
            return self.client.queue_event(&up, true);
        }
        let result = self.client.release_request(&up).await;
        // A release that was not sent in time was removed from the outbox,
        // so the drop queues it again without waiting for the reply.
        self.armed = matches!(result, Err(Error::SendTimeout(_)));
        result.map(drop)
    }
}

impl Drop for ButtonHold {
    fn drop(&mut self) {
        if self.armed {
            let up = Hid {
                command: self.command,
                state: ButtonState::Up,
            };
            let _ = self.client.queue_event(&up, true);
        }
    }
}

/// A queued request whose answer is read later, with [`Client::check_reply`],
/// `Client::wait_reply` or `Client::wait_press`. Made by
/// [`Client::request_later`], `Client::queue_siri_key` and
/// `Client::queue_press`.
pub(super) struct PendingReply {
    /// Message identifier of the request.
    id: &'static str,
    xid: u32,
    rx: oneshot::Receiver<Reply>,
    /// End of the wait for the answer.
    deadline: tokio::time::Instant,
    /// Place of the request in the outbox.
    queued: Queued,
    /// [`Shared::reads`] when the request was queued.
    reads: u64,
    /// [`SilentTimeouts::seq`] when the request was queued.
    seq: u64,
}

/// Queues the close messages that are not queued yet and tells the task to
/// close the connection when dropped, see [`Inner::close_now`].
struct CloseOnDrop<'a>(&'a Inner);

impl Drop for CloseOnDrop<'_> {
    fn drop(&mut self) {
        let inner = self.0;
        inner.close_now(&mut inner.shared.outbox());
        inner.shared.wake.notify_one();
    }
}

/// Presses Wake again after the Wake of a `turn_on`, see [`Client::turn_on`].
/// `epoch` is the value of [`Shared::wake_epoch`] for that `turn_on`. Holds
/// no client while it waits, so the connection can close.
async fn wake_again(inner: Weak<Inner>, epoch: u32) {
    for _ in 0..WAKE_AGAIN_MAX {
        tokio::time::sleep(WAKE_AGAIN_AFTER).await;
        let Some(inner) = inner.upgrade() else {
            return;
        };
        let client = Client { inner };
        let shared = &client.inner.shared;
        if !client.inner.link.is_open()
            || shared.wake_epoch.load(Ordering::Relaxed) != epoch
            || client.last_power_state() != AttentionState::Asleep
        {
            return;
        }
        tracing::debug!(parent: &client.inner.span, "still asleep, Wake again");
        if let Err(err) = client.press(HidCommand::Wake).await {
            tracing::debug!(parent: &client.inner.span, %err, "Wake again failed");
            return;
        }
    }
}

/// True if a request from [`Client::start_request`] got no answer in time.
const fn unanswered<T>(result: &Result<T, Error>) -> bool {
    matches!(result, Err(Error::Timeout))
}

/// The time `limit` from now.
fn deadline_after(limit: Duration) -> tokio::time::Instant {
    let now = tokio::time::Instant::now();
    // A very long limit, for example `Duration::MAX`, would overflow.
    now.checked_add(limit)
        .unwrap_or_else(|| now + Duration::from_hours(100 * 365 * 24))
}

/// Logs each optional connect request that failed, with its message ID.
fn log_failed<T>(results: &[(&str, Result<T, Error>)]) {
    for (id, result) in results {
        if let Err(err) = result {
            tracing::debug!(%err, "{id} failed");
        }
    }
}

/// Runs pair-verify on `stream`. Returns the shared secret. `limits` has the
/// time for each step and the time for each write. On an error that
/// is not a stall ([`Error::is_stall`]), closes `stream` with
/// [`tcp::close_gracefully`], in at most [`SHUTDOWN_TIMEOUT`].
async fn verify<S>(
    stream: &mut S,
    conn: &mut Connection,
    credentials: &Credentials,
    limits: (Duration, Duration),
) -> Result<SharedSecret, Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let result: Result<_, Error> = async {
        let mut buf = Vec::with_capacity(256);
        let mut rng = rng::os();
        let (m1, state) = pair_verify::start(credentials, &mut rng);
        let m2 = pairing_step(stream, conn, Step::VerifyM1, &m1, &mut buf, limits).await?;
        let (m3, state) = state.handle_m2(&m2)?;
        let m4 = pairing_step(stream, conn, Step::VerifyM3, &m3, &mut buf, limits).await?;
        Ok(state.handle_m4(&m4)?)
    }
    .await;
    if let Err(err) = &result {
        tracing::debug!(%err, "pair-verify failed");
        // A device that does not answer would only delay the new try.
        if !err.is_stall() {
            tcp::close_gracefully(stream, SHUTDOWN_TIMEOUT).await;
        }
    }
    result
}

/// `io` has the stream, its connection state and the time limit of a write.
async fn run<S>(
    io: (S, Connection, Duration),
    shared: Arc<Shared>,
    link: LinkTx,
    events: broadcast::Sender<Event>,
    now_playing: watch::Sender<NowPlaying>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let session = run_session(io, &shared, link, events, now_playing);
    link::run_until_dropped(session, &shared.dropped).await;
}

async fn run_session<S>(
    (mut stream, mut conn, write_timeout): (S, Connection, Duration),
    shared: &Shared,
    link: LinkTx,
    events: broadcast::Sender<Event>,
    now_playing: watch::Sender<NowPlaying>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // Waiting requests fail at once. The text state can hold a password.
    let mut guard = CloseGuard::new(link, || {
        shared.outbox().pending.clear();
        shared.close_text();
    });
    // Swapped with the outbox buffer, so both keep their capacity.
    let mut batch = Vec::new();
    let result: Result<(), Error> = async {
        loop {
            tokio::select! {
                () = shared.wake.notified() => {
                    let (close, stalled) = {
                        let mut out = shared.outbox();
                        std::mem::swap(&mut out.buf, &mut batch);
                        out.batches.take();
                        (out.close, out.stalled)
                    };
                    // After `close`, the rest is sent and the close is clean.
                    if stalled && !close {
                        return Err(Error::NoAnswer("requests"));
                    }
                    let mut rest = batch.as_slice();
                    while let Some((len, tail)) = rest.split_first_chunk::<4>() {
                        let (payload, tail) = tail.split_at(u32::from_le_bytes(*len) as usize);
                        conn.send(FrameType::E_OPACK, payload);
                        rest = tail;
                    }
                    batch.clear();
                    flush(&mut stream, &mut conn, write_timeout).await?;
                    if close {
                        return Ok(());
                    }
                }
                n = stream.read_buf(conn.receive_buffer(READ_CHUNK)) => {
                    if n? == 0 {
                        return Err(Error::Disconnected);
                    }
                    shared.reads.fetch_add(1, Ordering::Relaxed);
                    while let Some(frame) = conn.poll_frame()? {
                        dispatch(frame.ty, frame.payload, shared, &events, &now_playing);
                    }
                }
            }
        }
    }
    .await;
    let clean = result.is_ok();
    if clean {
        // Before the link closes, so `close` returns after the device read all.
        tcp::close_gracefully(&mut stream, SHUTDOWN_TIMEOUT).await;
    }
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
    // Before the close below, so `closed` returns before it starts.
    drop(guard);
    // Receivers see the close also while the close below waits.
    drop((now_playing, events));
    if !clean {
        tcp::close_gracefully(&mut stream, SHUTDOWN_TIMEOUT).await;
    }
}

fn dispatch(
    ty: FrameType,
    payload: Bytes,
    shared: &Shared,
    events: &broadcast::Sender<Event>,
    now_playing: &watch::Sender<NowPlaying>,
) {
    if ty != FrameType::E_OPACK {
        tracing::trace!(ty = ty.0, "ignoring frame");
        return;
    }
    let msg = match Message::decode(&payload) {
        Ok(msg) => msg,
        Err(err) => {
            tracing::debug!(%err, len = payload.len(), "invalid OPACK payload");
            #[cfg(feature = "sensitive-logs")]
            tracing::trace!(?payload, "invalid OPACK payload");
            return;
        }
    };
    tracing::trace!(id = ?msg.id(), kind = ?msg.kind(), xid = ?msg.xid(), len = payload.len(), "received");
    #[cfg(feature = "sensitive-logs")]
    tracing::trace!(?msg, "received");
    match msg.kind() {
        Some(MessageType::Event) if msg.id() == Some(event::NOW_PLAYING_INFO) => {
            // The first event that can be read is always a change, also when
            // it is empty, so the merge task learns that the device sent data.
            let first = shared.now_playing_known.load(Ordering::Relaxed) != NP_KNOWN;
            let mut result = Ok(false);
            now_playing.send_if_modified(|np| {
                result = np.apply(&msg);
                result.as_ref().is_ok_and(|&changed| changed || first)
            });
            match result {
                // After the send: who sees the flag also sees the value.
                Ok(_) if first => shared.now_playing_known.store(NP_KNOWN, Ordering::Release),
                Ok(_) => {}
                Err(err) => {
                    tracing::debug!(%err, "now playing event not read");
                    shared.set_now_playing(NP_UNKNOWN, NP_UNREADABLE);
                }
            }
        }
        Some(MessageType::Event) => {
            // The form in use gives the same data. Before the form is set,
            // the fetch answer or the legacy registration gives it.
            if shared.unused_flags_event(msg.id()) {
                return;
            }
            if let Some(event) = Event::parse(&msg) {
                match event {
                    Event::ScreenChanged { guide_supported } => {
                        shared
                            .guide_supported
                            .store(to_flag(Some(guide_supported)), Ordering::Relaxed);
                        // The answer to our fetch: the screen did not change.
                        if !shared.screen_fetch_done.swap(true, Ordering::Relaxed) {
                            return;
                        }
                    }
                    Event::SiriStatus { enabled } => shared
                        .siri_enabled
                        .store(to_flag(Some(enabled)), Ordering::Relaxed),
                    Event::SystemStatus(state) => shared.power_event(state),
                    Event::MediaControl(flags) => shared
                        .media_controls
                        .store(MEDIA_KNOWN | u64::from(flags.0), Ordering::Relaxed),
                    // The state is set before the event is sent, so a read
                    // after the event sees it.
                    Event::TextInputStarted | Event::TextInputStopped | Event::TextInputChanged => {
                        shared.text_event(event, &msg);
                    }
                    _ => {}
                }
                let _ = events.send(event);
            } else {
                // Debug, not trace: unknown events help to find tvOS changes.
                tracing::debug!(id = ?msg.id(), "ignoring device event");
            }
        }
        Some(MessageType::Response) | None => {
            if let Some((reply, error)) = answered(&msg, shared, events) {
                let _ = reply.send(error.map_or(Ok(payload), Err));
            }
        }
        Some(MessageType::Request) => {
            // The iPhone remote has no handler for any request of the device.
            // Each gets the error of a missing handler. Only the answer to
            // `_siriEndpoint` skips the outbox limit, as a release does.
            let endpoint = matches!(Event::parse(&msg), Some(Event::SiriEndpoint));
            if let Some(xid) = msg.xid() {
                let pushed = shared.outbox().push(&NoHandlerReply, xid, endpoint);
                match pushed {
                    Ok(_) => shared.wake.notify_one(),
                    Err(err) => {
                        tracing::debug!(%err, id = ?msg.id(), xid, "no-handler answer dropped");
                    }
                }
            }
            if endpoint {
                tracing::debug!(xid = ?msg.xid(), "Siri endpoint");
                let _ = events.send(Event::SiriEndpoint);
            } else {
                // Debug, not trace: unknown requests help to find tvOS changes.
                tracing::debug!(id = ?msg.id(), xid = ?msg.xid(), "unknown device request");
            }
        }
    }
}

/// Handles the response `msg`. Returns the sender of the request that waits
/// for it, with the error to give it in the place of the payload, if any.
/// The answer to the kept flags fetch is read first, see
/// [`Shared::media_fetch_answered`].
fn answered(
    msg: &Message<'_>,
    shared: &Shared,
    events: &broadcast::Sender<Event>,
) -> Option<(oneshot::Sender<Reply>, Option<ratv_companion::Error>)> {
    let xid = msg.xid()?;
    // The kept id is 0 when no flags fetch waits.
    let media_fetch = xid != 0 && shared.media_fetch.load(Ordering::Relaxed) == xid;
    if media_fetch {
        shared.media_fetch_answered(xid, msg, events);
    }
    let (reply, unreadable, text_start) = shared.outbox().answered(xid, msg);
    // After the outbox lock is released: the text state is locked first.
    if text_start {
        shared.text_start_answered(xid, msg);
    } else if let Some(reply) = reply {
        return Some((reply, msg.error().or(unreadable)));
    } else if media_fetch {
        // The flags fetch of `refresh`: no call waits for the answer.
        if let Some(err) = msg.error() {
            tracing::debug!(xid, %err, "FetchMediaControlStatus failed");
        }
    } else {
        tracing::debug!(xid, "response without request");
    }
    None
}

#[cfg(test)]
mod tests {
    use ratv_codec::bplist::Value as P;
    use ratv_codec::opack::Encoder;

    use super::*;

    /// `NowPlayingInfo` event with `data` as the archive.
    fn now_playing_event(data: &[u8]) -> Bytes {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_i").str(event::NOW_PLAYING_INFO);
            e.str("_t").int(MessageType::Event as i64);
            e.str("_c").dict(1, |e| {
                e.str("NowPlayingInfoKey").data(data);
            });
        });
        out.into()
    }

    /// Archive with a state, a rate, a title, a position and a 20 kB image.
    fn archive(title: &str, state: i64, elapsed: f64) -> Vec<u8> {
        let dict = |entries: Vec<(&'static str, P<'static>)>| -> P<'static> {
            P::Dict(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
        };
        dict(vec![
            ("$top", dict(vec![("root", P::Uid(1))])),
            (
                "$objects",
                P::Array(vec![
                    P::String("$null".into()),
                    dict(vec![
                        ("playbackState", P::Uid(2)),
                        ("playbackRate", P::Uid(3)),
                        ("metadata", P::Uid(4)),
                        ("imageData", P::Uid(5)),
                    ]),
                    P::Int(state),
                    P::Real(if state == 1 { 1.0 } else { 0.0 }),
                    dict(vec![
                        ("title", P::Uid(6)),
                        ("timeOffset", P::Real(elapsed)),
                        ("timestamp", P::Real(100.0)),
                    ]),
                    P::Data(vec![0xAB; 20_000].into()),
                    P::String(title.to_owned().into()),
                ]),
            ),
        ])
        .encode()
    }

    /// Archive whose root has no fields.
    fn empty_archive() -> Vec<u8> {
        P::Dict(vec![
            ("$top".into(), P::Dict(vec![("root".into(), P::Uid(1))])),
            (
                "$objects".into(),
                P::Array(vec![P::String("$null".into()), P::Dict(Vec::new())]),
            ),
        ])
        .encode()
    }

    #[test]
    fn wake_waits_after_sleep() {
        let shared = Shared::default();
        assert_eq!(shared.wake_wait(), None);
        shared.power_event(AttentionState::Asleep);
        let wait = shared.wake_wait().unwrap();
        assert!(wait > Duration::from_secs(5), "{wait:?}");
        // A sleep that started 5 s ago: a repeated asleep event or an unknown
        // state does not move it.
        let old = tokio::time::Instant::now() - Duration::from_secs(5);
        *shared.asleep_at.lock().unwrap() = Some(old);
        shared.power_event(AttentionState::Asleep);
        shared.power_event(AttentionState::Unknown);
        assert!(shared.wake_wait().unwrap() <= Duration::from_secs(1));
        // Long ago: no wait.
        *shared.asleep_at.lock().unwrap() = Some(tokio::time::Instant::now() - WAKE_AFTER_SLEEP);
        assert_eq!(shared.wake_wait(), None);
        // Awake: no wait, and the next sleep starts new.
        shared.power_event(AttentionState::Awake);
        assert_eq!(*shared.asleep_at.lock().unwrap(), None);
    }

    #[test]
    fn clicks_set_and_clear_sleep_start() {
        let shared = Shared::default();
        let at = || *shared.asleep_at.lock().unwrap();
        // Other buttons and a Wake while awake change nothing.
        shared.clicked(HidCommand::Select, tokio::time::Instant::now());
        shared.clicked(HidCommand::Wake, tokio::time::Instant::now());
        assert_eq!(at(), None);
        shared.clicked(HidCommand::Sleep, tokio::time::Instant::now());
        let start = at().unwrap();
        // A second Sleep keeps the start.
        shared.clicked(HidCommand::Sleep, start + WAKE_AFTER_SLEEP);
        assert_eq!(at(), Some(start));
        // A Wake that can be too early keeps it.
        shared.clicked(HidCommand::Wake, start + Duration::from_secs(5));
        assert_eq!(at(), Some(start));
        shared.clicked(HidCommand::Select, start + WAKE_AFTER_SLEEP);
        assert_eq!(at(), Some(start));
        // A Wake 6 s after the start clears it.
        shared.clicked(HidCommand::Wake, start + WAKE_AFTER_SLEEP);
        assert_eq!(at(), None);
    }

    /// `FetchAttentionState` response with `state`.
    fn attention_reply(state: i64) -> Bytes {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_i").str("FetchAttentionState");
            e.str("_t").int(MessageType::Response as i64);
            e.str("_c").dict(1, |e| {
                e.str("state").int(state);
            });
        });
        out.into()
    }

    #[test]
    fn attention_codes_round_trip() {
        for state in [
            AttentionState::Unknown,
            AttentionState::Asleep,
            AttentionState::Screensaver,
            AttentionState::Awake,
            AttentionState::Idle,
        ] {
            assert_eq!(attention_from(attention_code(state)), state);
        }
        // A state from the device is never "not set", also when it is unknown.
        assert_ne!(attention_code(AttentionState::Unknown), NO_ATTENTION);
        assert_eq!(attention_from(NO_ATTENTION), AttentionState::Unknown);
        assert_eq!(attention_from(WOKE), AttentionState::Awake);
        let shared = Shared::default();
        assert_eq!(shared.attention.load(Ordering::Relaxed), NO_ATTENTION);
        shared.power_event(AttentionState::Screensaver);
        let code = shared.attention.load(Ordering::Relaxed);
        assert_eq!(attention_from(code), AttentionState::Screensaver);
        // An unknown state from the device is kept over the connect fetch answer.
        shared.power_event(AttentionState::Unknown);
        shared.power_answered(Ok(attention_reply(3)), &Span::none());
        let code = shared.attention.load(Ordering::Relaxed);
        assert_eq!(attention_from(code), AttentionState::Unknown);
    }

    #[test]
    fn refresh_probe_from_connect_fetches() {
        let shared = Shared::default();
        let probe = || shared.refresh_probe.load(Ordering::Relaxed);
        assert_eq!(probe(), PROBE_NOW_PLAYING);
        shared.set_refresh_probe(true, false);
        assert_eq!(probe(), PROBE_POWER);
        shared.set_refresh_probe(true, true);
        assert_eq!(probe(), PROBE_NONE);
        shared.set_refresh_probe(false, true);
        assert_eq!(probe(), PROBE_NOW_PLAYING);
        assert!(unanswered::<()>(&Err(Error::Timeout)));
        assert!(!unanswered(&Ok(())));
        assert!(!unanswered::<()>(&Err(Error::Closed)));
    }

    #[test]
    fn now_playing_known_from_unknown() {
        // A fetch that got no answer keeps the value unknown; an answer makes
        // it known.
        let shared = Shared::default();
        shared.fetches_answered(false, true);
        assert_eq!(shared.now_playing_known.load(Ordering::Relaxed), NP_UNKNOWN);
        shared.fetches_answered(true, true);
        assert_eq!(shared.now_playing_known.load(Ordering::Relaxed), NP_KNOWN);

        // A readable event makes it known and is a change.
        let shared = Shared::default();
        let (events, _) = broadcast::channel(1);
        let (tx, rx) = watch::channel(NowPlaying::default());
        let event = now_playing_event(&empty_archive());
        dispatch(FrameType::E_OPACK, event, &shared, &events, &tx);
        assert_eq!(shared.now_playing_known.load(Ordering::Relaxed), NP_KNOWN);
        assert!(rx.has_changed().unwrap());
    }

    /// `SupportedActions` event.
    fn screen_event(guide: bool) -> Bytes {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_i").str(event::SUPPORTED_ACTIONS);
            e.str("_t").int(MessageType::Event as i64);
            e.str("_c").dict(1, |e| {
                e.str("GuideSupportedKey").bool(guide);
            });
        });
        out.into()
    }

    #[test]
    fn screen_fetch_answer_not_sent() {
        let shared = Shared::default();
        let (events, mut rx) = broadcast::channel(4);
        let (tx, _) = watch::channel(NowPlaying::default());
        let guide = |shared: &Shared| from_flag(shared.guide_supported.load(Ordering::Relaxed));

        dispatch(
            FrameType::E_OPACK,
            screen_event(true),
            &shared,
            &events,
            &tx,
        );
        assert_eq!(guide(&shared), Some(true));
        assert!(rx.try_recv().is_err());
        dispatch(
            FrameType::E_OPACK,
            screen_event(false),
            &shared,
            &events,
            &tx,
        );
        assert_eq!(guide(&shared), Some(false));
        assert_eq!(
            rx.try_recv().unwrap(),
            Event::ScreenChanged {
                guide_supported: false
            }
        );

        // After a failed fetch, the first event is sent.
        let shared = Shared::default();
        shared.fetches_answered(true, false);
        dispatch(
            FrameType::E_OPACK,
            screen_event(true),
            &shared,
            &events,
            &tx,
        );
        assert_eq!(
            rx.try_recv().unwrap(),
            Event::ScreenChanged {
                guide_supported: true
            }
        );
    }

    #[test]
    fn now_playing_known_only_when_read() {
        let shared = Shared::default();
        let (events, _) = broadcast::channel(1);
        let (tx, mut rx) = watch::channel(NowPlaying::default());
        let state = || shared.now_playing_known.load(Ordering::Relaxed);

        // Cannot be read: not known, no change.
        dispatch(
            FrameType::E_OPACK,
            now_playing_event(b"x"),
            &shared,
            &events,
            &tx,
        );
        assert_eq!(state(), NP_UNREADABLE);
        assert!(!rx.has_changed().unwrap());
        // A fetch answer after it does not make the value known.
        shared.fetches_answered(true, true);
        assert_eq!(state(), NP_UNREADABLE);

        // The first event that can be read is a change, also when empty.
        let empty = empty_archive();
        dispatch(
            FrameType::E_OPACK,
            now_playing_event(&empty),
            &shared,
            &events,
            &tx,
        );
        assert_eq!(state(), NP_KNOWN);
        assert!(rx.has_changed().unwrap());
        rx.borrow_and_update();

        // The same event again is no change. One that cannot be read keeps
        // the value known.
        dispatch(
            FrameType::E_OPACK,
            now_playing_event(&empty),
            &shared,
            &events,
            &tx,
        );
        assert!(!rx.has_changed().unwrap());
        dispatch(
            FrameType::E_OPACK,
            now_playing_event(b"x"),
            &shared,
            &events,
            &tx,
        );
        assert_eq!(state(), NP_KNOWN);
        assert!(!rx.has_changed().unwrap());
    }

    /// OPACK message with type `ty`, plus the two entries that `fields`
    /// writes.
    fn message(ty: MessageType, fields: impl FnOnce(&mut Encoder<'_>)) -> Bytes {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_t").int(ty as i64);
            fields(e);
        });
        out.into()
    }

    /// Flags event with the name `id` and `flags` under `key`.
    fn flags_event(id: &str, key: &str, flags: i64) -> Bytes {
        message(MessageType::Event, |e| {
            e.str("_i").str(id);
            e.str("_c").dict(1, |e| {
                e.str(key).int(flags);
            });
        })
    }

    /// Checks allocations of received messages. The counter is per thread.
    /// The flags events and the answer to a flags fetch are in
    /// `dispatch_flags_allocations`.
    #[test]
    fn dispatch_allocations() {
        use allocation_counter::measure;

        let shared = Shared::default();
        let (events, _events_rx) = broadcast::channel(4);
        let (tx, mut rx) = watch::channel(NowPlaying::default());
        let measured = |payload: &Bytes| {
            let payload = payload.clone();
            measure(|| dispatch(FrameType::E_OPACK, payload, &shared, &events, &tx))
        };

        let playing = now_playing_event(&archive("Nocturne", 1, 10.0));
        // The first call stores the title, the image and the state.
        measured(&playing);
        let np = rx.borrow_and_update();
        assert_eq!(np.title.as_deref(), Some("Nocturne"));
        assert_eq!(np.artwork.as_ref().map(Bytes::len), Some(20_000));
        assert_eq!(
            np.state,
            Some(ratv_companion::now_playing::PlaybackState::Playing)
        );
        drop(np);
        let info = measured(&playing);
        // The OPACK message: 2. The archive: 5.
        assert!(info.count_total <= 7, "same now playing allocated {info:?}");
        assert!(!rx.has_changed().unwrap());
        // The message was decoded.
        assert!(info.count_total >= 1, "same now playing allocated {info:?}");
        let paused = now_playing_event(&archive("Nocturne", 2, 11.0));
        let info = measured(&paused);
        // As above. The new value is set in place.
        assert!(
            info.count_total <= 7,
            "now playing change allocated {info:?}"
        );
        assert_eq!(
            rx.borrow().state,
            Some(ratv_companion::now_playing::PlaybackState::Paused)
        );

        let (reply, mut reply_rx) = oneshot::channel();
        shared.outbox().pending.push((7, reply));
        let response = message(MessageType::Response, |e| {
            e.str("_x").int(7);
            e.str("_c").dict(0, |_| {});
        });
        let info = measured(&response);
        // The OPACK message.
        assert!(info.count_total <= 1, "response allocated {info:?}");
        assert!(matches!(reply_rx.try_recv(), Ok(Ok(_))));
        assert!(shared.outbox().pending.is_empty());
    }

    /// Checks allocations of the received media control flags: the events
    /// of both forms, in the form in use and in the other one, and the
    /// answer to the kept flags fetch. The counter is per thread.
    #[test]
    fn dispatch_flags_allocations() {
        use allocation_counter::measure;

        let shared = Shared::default();
        let (events, mut events_rx) = broadcast::channel(4);
        let (tx, _rx) = watch::channel(NowPlaying::default());
        let flags = || shared.media_controls.load(Ordering::Relaxed);
        let measured = |payload: &Bytes| {
            let payload = payload.clone();
            measure(|| dispatch(FrameType::E_OPACK, payload, &shared, &events, &tx))
        };
        let sent = |bits| Ok(Event::MediaControl(MediaControlFlags(bits)));

        let media = flags_event(event::MEDIA_CONTROL, "_mcF", 0x103);
        let status = flags_event(event::MEDIA_CONTROL_STATUS, "MediaControlFlags", 0x003);
        // No form is set: the event changes nothing.
        let info = measured(&media);
        assert!(info.count_total <= 2, "early _iMC allocated {info:?}");
        assert_eq!(flags(), 0);
        assert!(events_rx.try_recv().is_err());
        let info = measured(&status);
        assert!(info.count_total <= 2, "early status allocated {info:?}");
        assert_eq!(flags(), 0);
        assert!(events_rx.try_recv().is_err());
        shared.media_form.store(FORM_LEGACY, Ordering::Relaxed);
        let legacy = measured(&media);
        // The OPACK message.
        assert!(legacy.count_total <= 2, "_iMC allocated {legacy:?}");
        assert_eq!(flags(), MEDIA_KNOWN | 0x103);
        assert_eq!(events_rx.try_recv(), sent(0x103));
        // The event of the form that is not in use changes nothing.
        let info = measured(&status);
        let most = legacy.count_total;
        assert!(info.count_total <= most, "unused status {info:?}");
        assert_eq!(flags(), MEDIA_KNOWN | 0x103);
        assert!(events_rx.try_recv().is_err());
        // The status form: the same events, the other way around.
        shared.media_form.store(FORM_STATUS, Ordering::Relaxed);
        let info = measured(&status);
        assert!(info.count_total <= most, "status allocated {info:?}");
        assert_eq!(flags(), MEDIA_KNOWN | 0x003);
        assert_eq!(events_rx.try_recv(), sent(0x003));
        let info = measured(&media);
        assert!(info.count_total <= most, "unused _iMC allocated {info:?}");
        assert_eq!(flags(), MEDIA_KNOWN | 0x003);
        assert!(events_rx.try_recv().is_err());

        // A response with flags that a call waits for, and the same
        // response as the answer to the kept flags fetch.
        let with_flags = |xid| {
            message(MessageType::Response, |e| {
                e.str("_x").int(xid);
                e.str("_c").dict(1, |e| {
                    e.str("MediaControlFlags").int(0x603);
                });
            })
        };
        let (reply, mut reply_rx) = oneshot::channel();
        shared.outbox().pending.push((8, reply));
        let plain = measured(&with_flags(8));
        assert!(matches!(reply_rx.try_recv(), Ok(Ok(_))));
        // Not the kept id: the flags stay.
        assert_eq!(flags(), MEDIA_KNOWN | 0x003);
        shared.media_fetch.store(9, Ordering::Relaxed);
        let info = measured(&with_flags(9));
        assert!(
            info.count_total <= plain.count_total,
            "flags fetch answer allocated {info:?}, a response {plain:?}"
        );
        assert_eq!(flags(), MEDIA_KNOWN | 0x603);
        assert_eq!(events_rx.try_recv(), sent(0x603));
        assert_eq!(shared.media_fetch.load(Ordering::Relaxed), 0);
    }

    /// Response with the `_x` `xid`: an error answer, or an answer with
    /// `flags` in `MediaControlFlags`, or with an empty content.
    fn fetch_answer(xid: u32, flags: Option<i64>, error: bool) -> Bytes {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3 + usize::from(error), |e| {
            e.str("_t").int(MessageType::Response as i64);
            e.str("_x").int(i64::from(xid));
            if error {
                e.str("_ec").int(-6705);
            }
            e.str("_c").dict(usize::from(flags.is_some()), |e| {
                if let Some(flags) = flags {
                    e.str("MediaControlFlags").int(flags);
                }
            });
        });
        out.into()
    }

    /// The background task reads the answer to the kept flags fetch: it
    /// sets the status form and the flags, and clears the kept id.
    #[test]
    fn flags_fetch_answer_sets_form_and_flags() {
        const KEPT: u32 = 5;
        // What the answer gives, with the form before it: the form, the
        // stored flags and the event.
        let after = |form: u8, answer: Bytes| {
            let shared = Shared::default();
            shared.media_form.store(form, Ordering::Relaxed);
            shared.media_fetch.store(KEPT, Ordering::Relaxed);
            let (events, mut events_rx) = broadcast::channel(4);
            let (tx, _rx) = watch::channel(NowPlaying::default());
            dispatch(FrameType::E_OPACK, answer, &shared, &events, &tx);
            let event = events_rx.try_recv().ok();
            assert!(events_rx.try_recv().is_err(), "more than one event");
            (
                shared.media_form.load(Ordering::Relaxed),
                shared.media_controls.load(Ordering::Relaxed),
                event,
                shared.media_fetch.load(Ordering::Relaxed),
            )
        };
        let sent = Some(Event::MediaControl(MediaControlFlags(0x103)));
        // With flags, while no form is set.
        assert_eq!(
            after(FORM_UNSET, fetch_answer(KEPT, Some(0x103), false)),
            (FORM_STATUS, MEDIA_KNOWN | 0x103, sent, 0)
        );
        // Without flags.
        assert_eq!(
            after(FORM_UNSET, fetch_answer(KEPT, None, false)),
            (FORM_STATUS, 0, None, 0)
        );
        // An error answer, also one with flags.
        for flags in [None, Some(0x103)] {
            assert_eq!(
                after(FORM_UNSET, fetch_answer(KEPT, flags, true)),
                (FORM_UNSET, 0, None, 0),
                "{flags:?}"
            );
        }
        // After the legacy form was set.
        assert_eq!(
            after(FORM_LEGACY, fetch_answer(KEPT, Some(0x103), false)),
            (FORM_LEGACY, 0, None, 0)
        );
        // In the status form, as for the fetch of a refresh.
        assert_eq!(
            after(FORM_STATUS, fetch_answer(KEPT, Some(0x103), false)),
            (FORM_STATUS, MEDIA_KNOWN | 0x103, sent, 0)
        );
        assert_eq!(
            after(FORM_STATUS, fetch_answer(KEPT, Some(0x103), true)),
            (FORM_STATUS, 0, None, 0)
        );
        // An answer with another id is not read, and the kept id stays.
        assert_eq!(
            after(FORM_UNSET, fetch_answer(KEPT + 1, Some(0x103), false)),
            (FORM_UNSET, 0, None, KEPT)
        );
    }

    /// A response with the `_x` 0 is not the answer to a flags fetch: 0 is
    /// the kept id when no fetch waits.
    #[test]
    fn response_with_id_zero_is_no_flags_fetch_answer() {
        let shared = Shared::default();
        let (events, mut events_rx) = broadcast::channel(4);
        let (tx, _rx) = watch::channel(NowPlaying::default());
        let answer = fetch_answer(0, Some(0x103), false);
        dispatch(FrameType::E_OPACK, answer, &shared, &events, &tx);
        assert_eq!(shared.media_form.load(Ordering::Relaxed), FORM_UNSET);
        assert_eq!(shared.media_controls.load(Ordering::Relaxed), 0);
        assert!(events_rx.try_recv().is_err());
    }

    #[test]
    fn ids_skip_zero() {
        // The start value.
        assert_eq!(nonzero_id(0), 1);
        assert_eq!(nonzero_id(7), 7);
        assert_eq!(nonzero_id(u32::MAX), u32::MAX);
        // The step.
        assert_eq!(id_after(1), 2);
        assert_eq!(id_after(u32::MAX - 1), u32::MAX);
        assert_eq!(id_after(u32::MAX), 1);
        let counter = AtomicU32::new(u32::MAX);
        assert_eq!(take_id(&counter), u32::MAX);
        assert_eq!(take_id(&counter), 1);
        assert_eq!(take_id(&counter), 2);
        assert_eq!(counter.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn session_ids_count_up() {
        // Other tests can take ids at the same time, so only the order is known.
        let first = take_id(&SESSION_IDS);
        let second = take_id(&SESSION_IDS);
        assert_ne!(first, 0);
        assert!(second > first, "{first} {second}");
    }

    /// Request of the device with `id` and `xid`, as a device sends it.
    fn device_request(id: &str, xid: u32) -> Bytes {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(5, |e| {
            e.str("_i").str(id);
            e.str("_x").int(xid.into());
            e.str("_t").int(MessageType::Request as i64);
            e.str("_c").dict(0, |_| {});
            e.str("_btHP").bool(false);
        });
        out.into()
    }

    /// The last message in the outbox, which starts at `at`.
    fn queued_message(shared: &Shared, at: usize) -> Message<'static> {
        let out = shared.outbox();
        let (len, payload) = out.buf[at..].split_first_chunk::<4>().unwrap();
        assert_eq!(u32::from_le_bytes(*len) as usize, payload.len());
        Message::decode(payload).unwrap().into_owned()
    }

    #[test]
    fn full_outbox_drops_only_unknown_answers() {
        let shared = Shared::default();
        let (events, mut rx) = broadcast::channel(4);
        let (tx, _) = watch::channel(NowPlaying::default());
        let len = |shared: &Shared| shared.outbox().buf.len();

        // With room, an unknown request gets the no-handler answer and no event.
        dispatch(
            FrameType::E_OPACK,
            device_request("unknownRequest", 5),
            &shared,
            &events,
            &tx,
        );
        let answer = queued_message(&shared, 0);
        assert_eq!(answer.kind(), Some(MessageType::Response));
        assert_eq!(answer.xid(), Some(5));
        assert!(
            matches!(
                answer.error(),
                Some(ratv_companion::Error::Device { code: 58_822, .. })
            ),
            "{answer:?}"
        );
        assert!(rx.try_recv().is_err());

        // Over the limit, the answer to an unknown request is dropped.
        shared.outbox().buf.resize(MAX_OUTBOX + 1, 0);
        dispatch(
            FrameType::E_OPACK,
            device_request("unknownRequest", 6),
            &shared,
            &events,
            &tx,
        );
        assert_eq!(len(&shared), MAX_OUTBOX + 1);
        assert!(rx.try_recv().is_err());

        // The answer to `_siriEndpoint` is still queued, and the event is sent.
        dispatch(
            FrameType::E_OPACK,
            device_request(event::SIRI_ENDPOINT, 7),
            &shared,
            &events,
            &tx,
        );
        let answer = queued_message(&shared, MAX_OUTBOX + 1);
        assert_eq!(answer.xid(), Some(7));
        assert!(
            matches!(
                answer.error(),
                Some(ratv_companion::Error::Device { code: 58_822, .. })
            ),
            "{answer:?}"
        );
        assert_eq!(rx.try_recv().unwrap(), Event::SiriEndpoint);
    }

    /// Event `id` with the power state `state`.
    fn power_event(id: &str, state: i64) -> Bytes {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(3, |e| {
            e.str("_i").str(id);
            e.str("_t").int(MessageType::Event as i64);
            e.str("_c").dict(1, |e| {
                e.str("state").int(state);
            });
        });
        out.into()
    }

    #[test]
    fn both_power_events_set_power_state() {
        let shared = Shared::default();
        let (events, mut rx) = broadcast::channel(4);
        let (tx, _) = watch::channel(NowPlaying::default());
        let state = |shared: &Shared| attention_from(shared.attention.load(Ordering::Relaxed));
        for (id, code, expected) in [
            (event::SYSTEM_STATUS, 1, AttentionState::Asleep),
            (event::TV_SYSTEM_STATUS, 3, AttentionState::Awake),
            (event::TV_SYSTEM_STATUS, 2, AttentionState::Screensaver),
            (event::SYSTEM_STATUS, 3, AttentionState::Awake),
        ] {
            dispatch(
                FrameType::E_OPACK,
                power_event(id, code),
                &shared,
                &events,
                &tx,
            );
            assert_eq!(state(&shared), expected, "{id} {code}");
            assert_eq!(rx.try_recv().unwrap(), Event::SystemStatus(expected));
        }
    }

    /// A field with `before` and `after` as the text on each side of the
    /// cursor.
    fn field(before: &str, after: &str) -> TextField {
        TextField {
            text_before: before.into(),
            text_after: after.into(),
            title: None,
            secure: None,
        }
    }

    #[test]
    fn next_revision_joins_epoch_and_count() {
        // The first low half is 1, and each take gives one more.
        let counter = AtomicU32::new(0);
        assert_eq!(next_revision(7, &counter), (7 << 32) | 1);
        assert_eq!(next_revision(7, &counter), (7 << 32) | 2);
        assert_eq!(next_revision(7, &counter), (7 << 32) | 3);
        assert_eq!(counter.load(Ordering::Relaxed), 3);
        // After the largest count, the low half is 0.
        let counter = AtomicU32::new(u32::MAX);
        assert_eq!(next_revision(7, &counter), 7 << 32);
        assert_eq!(next_revision(7, &counter), (7 << 32) | 1);
        // The high half is the epoch that was passed.
        let counter = AtomicU32::new(4);
        assert_eq!(next_revision(0x1234_5678, &counter) >> 32, 0x1234_5678);
        // An epoch with the top bit set gives a negative value with the
        // same bits.
        let counter = AtomicU32::new(0);
        let revision = next_revision(0x8000_0001, &counter);
        assert!(revision < 0, "{revision}");
        assert_eq!(revision.cast_unsigned(), 0x8000_0001_0000_0001);
    }

    #[test]
    fn revision_epoch_is_set_once() {
        let epoch = revision_epoch();
        assert_ne!(epoch, 0);
        assert_eq!(revision_epoch(), epoch);
    }

    #[test]
    fn removes_last_graphemes() {
        let removed = |text: &str, count| {
            let mut text = text.to_owned();
            remove_last_graphemes(&mut text, count);
            text
        };
        assert_eq!(removed("abc", 0), "abc");
        assert_eq!(removed("abc", 1), "ab");
        assert_eq!(removed("abc", 2), "a");
        assert_eq!(removed("abc", 3), "");
        // A count above the number of clusters.
        assert_eq!(removed("abc", 4), "");
        assert_eq!(removed("abc", u32::MAX), "");
        assert_eq!(removed("", 0), "");
        assert_eq!(removed("", 1), "");
        // Each of these is one cluster: "e" with U+0301, a flag of two
        // regional indicators, an emoji with a skin tone and a ZWJ family
        // emoji.
        for cluster in [
            "e\u{301}",
            "\u{1F1F8}\u{1F1EA}",
            "\u{1F44D}\u{1F3FD}",
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
        ] {
            assert_eq!(removed(&format!("a{cluster}"), 1), "a", "{cluster:?}");
            assert_eq!(removed(&format!("a{cluster}b"), 2), "a", "{cluster:?}");
        }
        // A combining mark after an ASCII letter at the end of the text.
        assert_eq!(removed("abn\u{303}", 1), "ab");
    }

    #[test]
    fn remove_last_graphemes_allocations() {
        let mut text = String::from("abc e\u{301}\u{1F1F8}\u{1F1EA}\u{1F44D}\u{1F3FD}");
        let before = text.len();
        let info = allocation_counter::measure(|| remove_last_graphemes(&mut text, 2));
        assert_eq!(info.count_total, 0, "{info:?}");
        assert_eq!(text, "abc e\u{301}");
        assert!(text.len() < before);
    }

    #[test]
    fn kept_text_is_bounded() {
        // At the limit.
        check_kept_len(6, 4, 10).unwrap();
        check_kept_len(0, 10, 10).unwrap();
        // Over the limit: the error has the length that the text would have.
        let err = check_kept_len(6, 5, 10).unwrap_err();
        assert!(err.is_too_large(), "{err}");
        assert!(
            matches!(
                err,
                Error::Companion(ratv_companion::Error::FrameTooLarge(11))
            ),
            "{err}"
        );
        let err = check_kept_len(usize::MAX, 1, 10).unwrap_err();
        assert!(err.is_too_large(), "{err}");
    }

    #[test]
    fn change_over_the_bound_queues_nothing() {
        let shared = Shared::default();
        let mut kept = Kept::Field(KeptField {
            field: field("abcd", "ef"),
            uuid: [0x5A; 16],
        });
        let texts = |kept: &Kept| match kept {
            Kept::Field(kept) => (
                kept.field.text_before.clone(),
                kept.field.text_after.clone(),
            ),
            _ => panic!("no kept field"),
        };
        let queue = |event: &TextInputCommand<'_>| shared.outbox().push(event, 1, false).map(drop);
        let queued = || shared.outbox().buf.len();

        // One byte over the limit: nothing queued, the kept field stays.
        let err = change_kept_text(&mut kept, TextChange::Append("ghijk"), 10, queue).unwrap_err();
        assert!(err.is_too_large(), "{err}");
        assert!(
            matches!(
                err,
                Error::Companion(ratv_companion::Error::FrameTooLarge(11))
            ),
            "{err}"
        );
        assert_eq!(queued(), 0);
        assert_eq!(texts(&kept), ("abcd".to_owned(), "ef".to_owned()));

        // At the limit: one event queued, and the kept field has the text.
        change_kept_text(&mut kept, TextChange::Append("ghij"), 10, queue).unwrap();
        let event = queued_message(&shared, 0);
        assert_eq!(event.id(), Some("_tiC"));
        assert_eq!(texts(&kept), ("abcdghij".to_owned(), "ef".to_owned()));
    }

    #[test]
    fn text_change_with_nothing_to_send() {
        let empty = field("", "");
        let cursor_at_start = field("", "cd");
        let held = field("ab", "cd");
        // Nothing to send: no count and no text.
        assert_eq!(TextChange::Append("").planned(&held), None);
        assert_eq!(TextChange::Clear.planned(&empty), None);
        assert_eq!(TextChange::Set("").planned(&empty), None);
        assert_eq!(TextChange::Delete(0).planned(&held), None);
        assert_eq!(TextChange::Delete(1).planned(&cursor_at_start), None);
        // One event.
        assert_eq!(TextChange::Append("d").planned(&held), Some((0, "d")));
        assert_eq!(TextChange::Set("x").planned(&empty), Some((0, "x")));
        // The count covers the text on both sides of the cursor.
        assert_eq!(TextChange::Set("x").planned(&held), Some((4, "x")));
        assert_eq!(TextChange::Set("").planned(&held), Some((4, "")));
        assert_eq!(TextChange::Clear.planned(&cursor_at_start), Some((2, "")));
        // In UTF-16 code units: an emoji outside the BMP has two.
        let emoji = field("a\u{1F600}", "e\u{301}");
        assert_eq!(TextChange::Clear.planned(&emoji), Some((5, "")));
        // As given, also above the length.
        assert_eq!(TextChange::Delete(10).planned(&held), Some((10, "")));
    }

    #[test]
    fn text_change_is_applied_to_kept_field() {
        let changed = |change: TextChange<'_>| {
            let mut field = field("ab", "cd");
            change.apply(&mut field);
            (field.text_before, field.text_after)
        };
        let texts = |before: &str, after: &str| (before.to_owned(), after.to_owned());
        assert_eq!(changed(TextChange::Append("x")), texts("abx", "cd"));
        assert_eq!(changed(TextChange::Set("x")), texts("x", ""));
        assert_eq!(changed(TextChange::Clear), texts("", ""));
        assert_eq!(changed(TextChange::Delete(1)), texts("a", "cd"));
        assert_eq!(changed(TextChange::Delete(9)), texts("", "cd"));
    }

    #[test]
    fn text_field_debug_shows_lengths_only() {
        let field = TextField {
            text_before: "typed secret".into(),
            text_after: String::new(),
            title: Some("Search".into()),
            secure: Some(true),
        };
        assert_eq!(
            format!("{field:?}"),
            "TextField { text_before_len: 12, text_after_len: 0, title_len: Some(6), \
             secure: Some(true) }"
        );
    }

    #[test]
    fn text_state_debug_shows_only_whether_a_field_is_kept() {
        let shared = Shared::default();
        let text = format!("{shared:?}");
        assert!(text.contains("TextState { field: false, .. }"), "{text}");
        shared.text().kept = Kept::Field(KeptField {
            field: TextField {
                text_before: "typed secret".into(),
                text_after: "after it".into(),
                title: Some("Search".into()),
                secure: Some(true),
            },
            uuid: [0x5A; 16],
        });
        let text = format!("{shared:?}");
        assert!(text.contains("TextState { field: true, .. }"), "{text}");
        for hidden in ["typed secret", "after it", "Search"] {
            assert!(!text.contains(hidden), "{hidden}: {text}");
        }
        // The task ended: the state is gone.
        shared.close_text();
        let text = format!("{shared:?}");
        assert!(text.contains("TextState { field: false, .. }"), "{text}");
        assert!(matches!(shared.text().kept, Kept::None));
        assert!(shared.text().closed);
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
