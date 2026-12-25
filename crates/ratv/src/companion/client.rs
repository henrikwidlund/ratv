use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use ratv_companion::message::{
    self, Account, App, AttentionState, ButtonState, Event, FetchAccounts, FetchApps,
    FetchAttentionState, FetchSiriStatus, FetchSupportedActions, Hid, HidClick, HidCommand,
    Interest, LaunchApp, MediaControl, MediaControlFlags, Message, MessageType, NoHandlerReply,
    Outgoing, SessionStart, SessionStop, SiriStop, SwitchAccount, SystemInfo, TextInputStart,
    TextInputStop, Touch, TouchPhase, TouchStart, TouchStop, TvRemoteSessionStart,
    TvRemoteSessionStop, event,
};
use ratv_companion::now_playing::{FetchNowPlaying, NowPlaying};
use ratv_companion::text_input::{self, TextInputCommand, TextSession};
use ratv_companion::{Connection, FrameType};
use ratv_hap::{Credentials, SharedSecret, pair_verify};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::sync::{Notify, broadcast, oneshot, watch};
use tracing::{Instrument, Span};

use super::io::{Step, flush, pairing_step};
use crate::ClientOptions;
use crate::link::{self, Batches, CloseGuard, Link, LinkTx, Queued};
use crate::tcp::READ_CHUNK;
use crate::touch::{self, SwipeDirection};
use crate::{Argument, Error, log, mac, rng, tcp};

const EVENT_CAPACITY: usize = 32;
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
/// Encoded messages that are not sent yet. Checked before each push, so the
/// outbox can be larger than this by one message. These skip it: the button
/// releases of `press` (also the screensaver key up, and `tap`, which is a
/// key press of Select), `hold` and `ButtonHold`, the finger lifts at the
/// end of `swipe` and of each stroke of `swipe_direction`, the releases
/// from the drop guards of these and of `double_tap`, the Siri stop, the answer to
/// `_siriEndpoint`, and the close messages of `close` and of the drop of the
/// last clone (at most 8, see [`Inner::queue_stops`]). Releases sent with
/// the public `button` and `touch`, also the ones `double_tap` sends, do
/// not. The answer to another request of the device does not either: it is
/// dropped when the outbox is full.
const MAX_OUTBOX: usize = 1 << 20;
/// Longest wait of `close` for the answers to the close requests before
/// `_sessionStop`, as the iPhone remote of iOS 27.3.1 waits.
const STOP_WAIT: Duration = Duration::from_secs(2);
/// Registrations that the close removes, in the order of the iPhone remote
/// of iOS 27.3.1. It removes none for `TVSystemStatus`, and the library none
/// for `SystemStatus`.
const DEREGISTERED: [&str; 4] = [
    event::SUPPORTED_ACTIONS,
    event::NOW_PLAYING_INFO,
    event::SIRI_STATUS,
    event::MEDIA_CONTROL,
];

/// Own session id of the next connect, see [`take_id`]. One counter for the
/// process, as rapportd of tvOS 27.3.1 keeps one as a client.
static SESSION_IDS: AtomicU32 = AtomicU32::new(1);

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
    session_id: AtomicU64,
    /// True while a [`Siri`](super::Siri) exists.
    siri_active: AtomicBool,
    /// `_i` of the `_touchStart` answer that came before the connect
    /// returned. The close sends `_touchStop` with it.
    touch_id: OnceLock<i64>,
    /// True when the newest `_tiStart` that finished, at connect or in a
    /// text call, was answered in time without an error. The close then
    /// sends `_tiStop`.
    text_started: AtomicBool,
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
    /// for each of [`DEREGISTERED`], `_tiStop` when the text session is
    /// started, and `_touchStop` when the touch id is known. With `wait`,
    /// returns the waits for the answers of the requests. Queues them once
    /// for a connection, and not without a session.
    fn queue_stops(&self, out: &mut Outbox, wait: bool) -> [StopWait; 3] {
        if out.stop != Stop::None || !self.has_session() {
            return [None, None, None];
        }
        out.stop = Stop::Requests;
        let tv_remote = self.push_stop(out, &TvRemoteSessionStop, wait);
        for name in DEREGISTERED {
            let interest = Interest {
                register: &[],
                deregister: &[name],
            };
            self.push_stop(out, &interest, false);
        }
        let text = if self.text_started.load(Ordering::Relaxed) {
            self.push_stop(out, &TextInputStop, wait)
        } else {
            None
        };
        let touch = self.touch_id.get().copied();
        let touch = touch.and_then(|id| self.push_stop(out, &TouchStop { id }, wait));
        [tv_remote, text, touch]
    }

    /// Queues `_sessionStop` once for a connection, and not without a
    /// session. With `wait`, returns the wait for its answer.
    fn queue_session_stop(&self, out: &mut Outbox, wait: bool) -> StopWait {
        if out.stop == Stop::Session || !self.has_session() {
            return None;
        }
        out.stop = Stop::Session;
        let session_id = self.session_id.load(Ordering::Relaxed);
        self.push_stop(out, &SessionStop { session_id }, wait)
    }

    /// True if the session started and the task still reads the outbox.
    fn has_session(&self) -> bool {
        self.session_id.load(Ordering::Relaxed) != 0 && self.link.is_open()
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
    /// Last power state, see [`attention_code`] and [`WOKE`].
    /// [`NO_ATTENTION`] until the device says.
    attention: AtomicU8,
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

#[derive(Default)]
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
}

impl Shared {
    /// Records the power state from an event. Keeps the first time of a
    /// sleep, so a repeated asleep event does not move it.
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
            _ => *at = None,
        }
    }

    /// Updates the sleep start after a press or a click that worked. A
    /// Sleep key stores it when none is known. A Wake key sent at `sent`,
    /// 6 s or more after the start, clears it; an earlier Wake can be
    /// ignored by the device, so it keeps the start.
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
        // that came first is as new as this answer or newer.
        let code = attention_code(state);
        let flag = &self.attention;
        let _ = flag.compare_exchange(NO_ATTENTION, code, Ordering::Relaxed, Ordering::Relaxed);
    }

    /// Locks the outbox. A panic while locked cannot leave it invalid.
    fn outbox(&self) -> MutexGuard<'_, Outbox> {
        self.outbox.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Client {
    /// Connects to `addr`, runs pair-verify and starts a session.
    /// Fails with [`Error::InvalidArgument`] if `options` has a time limit of zero.
    ///
    /// The start messages follow the order of the iPhone remote of iOS
    /// 27.3.1. The connect registers for the events `_iMC`, `SiriStatus`,
    /// `TVSystemStatus`, `SystemStatus`, `SupportedActions` and
    /// `NowPlayingInfo`, one `_interest` event for each. It returns when
    /// each start request is answered or the time limit of a connect step
    /// passed, counted once for all of them. Only `_systemInfo` and
    /// `_sessionStart` must work; the connect fails when one of them fails.
    ///
    /// The TV closes an open connection that uses the same credentials.
    ///
    /// If this future is dropped before it ends, the connection closes: at
    /// once during pair-verify, else as when the client is dropped.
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
    /// once during pair-verify, else as when the client is dropped.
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
                session_id: AtomicU64::new(0),
                siri_active: AtomicBool::new(false),
                touch_id: OnceLock::new(),
                text_started: AtomicBool::new(false),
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
        let register = |name: &'static str| {
            let interest = Interest {
                register: &[name],
                deregister: &[],
            };
            client.queue_event(&interest, false)
        };
        // One limit for all start requests. The messages below are queued
        // here, in the order of the iPhone remote, with no wait;
        // `_touchStart` and `_tiStart` follow in `touch_text`. Replies are
        // matched by xid. An optional request that gets no answer does not
        // fail the connect.
        let deadline = deadline_after(step);
        let info = client.start_request(&info, deadline);
        let session = client.start_request(&session, deadline);
        let tv_remote = client.start_request(&TvRemoteSessionStart, deadline);
        let media = register(event::MEDIA_CONTROL);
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
            let touch = client.start_request(&TouchStart::default(), deadline);
            // Makes the device send keyboard focus events.
            let text = client.start_request(&TextInputStart, deadline);
            let (touch, text) = tokio::join!(touch, text);
            (tv_remote, touch, text)
        };
        let (info, session, (tv_remote, touch_start, text_input), siri, power, actions, playing) =
            tokio::join!(info, session, touch_text, siri, power, actions, playing);
        // Before the other replies, so a later error still stops the session.
        let session = session.map_err(|err| client.connect_error(err))?;
        let device = message::session_start_response(&Message::decode(&session)?)?;
        let id = message::combined_session_id(device, ours);
        client.session_started(id, &touch_start, &text_input);
        let info = info.map_err(|err| client.connect_error(err))?;
        shared.siri_answered(&info, siri.as_deref().ok());
        // If the device sent the now playing event, it came before this reply.
        shared.fetches_answered(playing.is_ok(), actions.is_ok());
        shared.set_refresh_probe(unanswered(&playing), unanswered(&power));
        shared.power_answered(power, &client.inner.span);
        // Older tvOS versions may not support these.
        log_failed(&[
            ("_touchStart", touch_start),
            ("TVRCSessionStart", tv_remote),
            ("_tiStart", text_input),
            ("FetchSupportedActionsEvent", actions),
            ("FetchCurrentNowPlayingInfoEvent", playing),
            ("FetchSiriStatus", siri),
        ]);
        media
            .and(siri_status)
            .and(tv_status)
            .and(status)
            .and(actions_interest)
            .and(playing_interest)
            .map_err(|err| client.connect_error(err))?;
        tracing::debug!("connected");
        Ok(client)
    }

    /// Keeps what the close needs after the session started: the combined
    /// session id `id`, the touch id of the `_touchStart` answer `touch`,
    /// and whether the `_tiStart` answer `text` started the text session.
    fn session_started(&self, id: u64, touch: &Result<Bytes, Error>, text: &Result<Bytes, Error>) {
        self.inner.session_id.store(id, Ordering::Relaxed);
        let id = touch
            .as_deref()
            .ok()
            .and_then(|reply| message::touch_start_response(&Message::decode(reply).ok()?));
        if let Some(id) = id {
            let _ = self.inner.touch_id.set(id);
        }
        let started = &self.inner.text_started;
        started.store(text.is_ok(), Ordering::Relaxed);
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
        let xid = self.next_xid();
        tracing::trace!(parent: &self.inner.span, id = M::ID, xid, "request");
        let start = Instant::now();
        let (reply, rx) = oneshot::channel();
        let queued = self.queue(msg, xid, Some(reply), false);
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
    // Async, so waiting for queue space can be added without an API change.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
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

    /// Queues two events, or neither: if the second one does not fit, the
    /// first one is removed again.
    fn queue_events<M: Outgoing>(&self, first: &M, second: &M) -> Result<(), Error> {
        let (x1, x2) = (self.next_xid(), self.next_xid());
        tracing::trace!(parent: &self.inner.span, id = M::ID, x1, x2, "events");
        {
            let mut out = self.inner.shared.outbox();
            // Checked while locked: the task clears `pending` after the link closes.
            if !self.inner.link.is_open() {
                return Err(Error::Closed);
            }
            let queued = out.push(first, x1, false)?;
            if let Err(err) = out.push(second, x2, false) {
                // The task cannot take the first one while the outbox is locked.
                let removed = out.remove(queued);
                debug_assert!(removed);
                return Err(err);
            }
        }
        self.inner.shared.wake.notify_one();
        Ok(())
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
            queued
        };
        self.inner.shared.wake.notify_one();
        Ok(queued)
    }

    /// Receives device events: media controls, Siri status, power state and
    /// screen changes, which the connect registers, and keyboard focus.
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

    /// Media controls that the now playing app supports. Usually read when
    /// connecting and updated with [`Event::MediaControl`]. Not zero while a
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
        self.inner.session_id.load(Ordering::Relaxed)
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
        self.request(&command).await.map(drop)
    }

    /// Returns the volume from 0.0 to 1.0. A device value outside that range
    /// is limited to it. Fails with [`Error::Companion`] if the reply has no
    /// volume, or a volume that is not finite or too large for f32.
    pub async fn volume(&self) -> Result<f32, Error> {
        let reply = self.request(&MediaControl::GetVolume).await?;
        let volume = message::volume_response(&Message::decode(&reply)?)?;
        // Volume is 0.0 to 1.0, so f32 is exact enough.
        #[allow(clippy::cast_possible_truncation)]
        let volume = volume as f32;
        // A finite f64 can be too large for f32.
        if !volume.is_finite() {
            return Err(ratv_companion::Error::InvalidField("_vol").into());
        }
        // `+ 0.0` turns -0.0 into 0.0.
        Ok(volume.clamp(0.0, 1.0) + 0.0)
    }

    /// Sets the volume from 0.0 to 1.0. NaN gives [`Error::InvalidArgument`];
    /// other values are limited to 0.0 to 1.0.
    pub async fn set_volume(&self, volume: f32) -> Result<(), Error> {
        let volume = crate::volume_level(volume)?;
        self.media(MediaControl::SetVolume(f64::from(volume))).await
    }

    /// Launches an app by bundle id.
    pub async fn launch_app(&self, bundle_id: &str) -> Result<(), Error> {
        self.request(&LaunchApp::BundleId(bundle_id))
            .await
            .map(drop)
    }

    /// Opens a URL in the app that handles it.
    pub async fn open_url(&self, url: &str) -> Result<(), Error> {
        self.request(&LaunchApp::Url(url)).await.map(drop)
    }

    /// Lists installed apps.
    pub async fn apps(&self) -> Result<Vec<App>, Error> {
        let reply = self.request(&FetchApps).await?;
        Ok(message::apps_response(&Message::decode(&reply)?)?)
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
    /// The flags come as an [`Event::MediaControl`]. The device sends them
    /// before the fetch answer, so they are usually set when this returns, but
    /// this call does not wait for them.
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
        self.send_event(&Interest {
            register: &[event::MEDIA_CONTROL],
            deregister: &[],
        })
        .await?;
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

    /// Text before the cursor of the focused text field. `None` if no text
    /// field has focus.
    /// Do not call the text methods at the same time: each call starts the
    /// text session again.
    pub async fn text(&self) -> Result<Option<String>, Error> {
        Ok(self.text_session().await?.map(|s| s.text))
    }

    /// Replaces the text of the focused text field. Fails with
    /// [`Error::NoTextField`] if no text field has focus. If it fails, for
    /// example with text that is too large ([`Error::is_too_large`]), the old
    /// text stays. See [`text`](Self::text) for calls at the same time.
    pub async fn set_text(&self, text: &str) -> Result<(), Error> {
        self.edit_text(text, true).await
    }

    /// Adds text at the cursor of the focused text field. Fails with
    /// [`Error::NoTextField`] if no text field has focus.
    /// See [`text`](Self::text) for calls at the same time.
    pub async fn append_text(&self, text: &str) -> Result<(), Error> {
        self.edit_text(text, false).await
    }

    /// Removes all text of the focused text field. Fails with
    /// [`Error::NoTextField`] if no text field has focus.
    /// See [`text`](Self::text) for calls at the same time.
    pub async fn clear_text(&self) -> Result<(), Error> {
        self.edit_text("", true).await
    }

    async fn edit_text(&self, text: &str, clear: bool) -> Result<(), Error> {
        let session = self.text_session().await?.ok_or(Error::NoTextField)?;
        let cleared = clear.then(|| text_input::clear_text(&session.uuid));
        let inserted = (!text.is_empty()).then(|| text_input::insert_text(&session.uuid, text));
        match (&cleared, &inserted) {
            (Some(c), Some(i)) => {
                self.queue_events(&TextInputCommand { data: c }, &TextInputCommand { data: i })
            }
            (Some(data), None) | (None, Some(data)) => {
                self.send_event(&TextInputCommand { data }).await
            }
            (None, None) => Ok(()),
        }
    }

    /// Restarts the text input session to get the current text field.
    async fn text_session(&self) -> Result<Option<TextSession>, Error> {
        let start = async {
            let start = self.request(&TextInputStart).await;
            // Not reached when this future is dropped first: the state then
            // stays as it was.
            let started = &self.inner.text_started;
            started.store(start.is_ok(), Ordering::Relaxed);
            start
        };
        let (stop, start) = tokio::join!(self.request(&TextInputStop), start);
        if let Err(err) = stop {
            tracing::debug!(parent: &self.inner.span, %err, "_tiStop failed");
        }
        let reply = start?;
        let msg = Message::decode(&reply)?;
        text_input::session(&msg).map_err(|err| {
            tracing::debug!(parent: &self.inner.span, %err, "unknown text input data");
            #[cfg(feature = "sensitive-logs")]
            tracing::trace!(parent: &self.inner.span, data = ?msg.field("_tiD"), "unknown text input data");
            err.into()
        })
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
    /// `Ok` does not mean that the device woke. Commands sent after it work,
    /// also before [`power_state`](Self::power_state) returns `Awake`, which
    /// takes about 5 s.
    pub async fn turn_on(&self) -> Result<(), Error> {
        if !self.inner.link.is_open() {
            return Err(Error::Closed);
        }
        if let Some(wait) = self.inner.shared.wake_wait() {
            tracing::debug!(parent: &self.inner.span, ?wait, "waiting before Wake");
            tokio::time::sleep(wait).await;
        }
        // The press clears the sleep start. The awake event comes later, so
        // a `turn_off` right after this starts a new sleep.
        self.press(HidCommand::Wake).await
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
    /// `NowPlayingInfo`, `SiriStatus` and `_iMC`; `_tiStop` when the newest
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
fn log_failed(results: &[(&str, Result<Bytes, Error>)]) {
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
    // Waiting requests fail at once.
    let mut guard = CloseGuard::new(link, || shared.outbox().pending.clear());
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
                    _ => {}
                }
                let _ = events.send(event);
            } else if msg.id() != Some(event::MEDIA_CONTROL_STATUS) {
                // Debug, not trace: unknown events help to find tvOS changes.
                tracing::debug!(id = ?msg.id(), "ignoring device event");
            }
        }
        Some(MessageType::Response) | None => {
            let Some(xid) = msg.xid() else { return };
            let reply = {
                let mut out = shared.outbox();
                out.pending
                    .iter()
                    .position(|(x, _)| *x == xid)
                    .map(|i| out.pending.swap_remove(i).1)
            };
            if let Some(reply) = reply {
                let _ = reply.send(msg.error().map_or(Ok(payload), Err));
            } else {
                tracing::debug!(xid, "response without request");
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

    /// Checks allocations of received messages. The counter is per thread.
    #[test]
    fn dispatch_allocations() {
        use allocation_counter::measure;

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

        let media = message(MessageType::Event, |e| {
            e.str("_i").str(event::MEDIA_CONTROL);
            e.str("_c").dict(1, |e| {
                e.str("_mcF").int(0x103);
            });
        });
        let info = measured(&media);
        // The OPACK message.
        assert!(info.count_total <= 2, "_iMC allocated {info:?}");
        assert_eq!(
            shared.media_controls.load(Ordering::Relaxed),
            MEDIA_KNOWN | 0x103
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

    #[test]
    fn outbox_debug_shows_no_content() {
        let shared = Shared::default();
        shared.outbox().buf.extend_from_slice(b"typed secret");
        let text = format!("{shared:?}");
        assert!(!text.contains("typed secret"), "{text}");
        assert!(text.contains("buf_len: 12"), "{text}");
    }
}
