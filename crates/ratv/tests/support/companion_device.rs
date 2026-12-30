// Fake Companion device. Included with `include!` by the tests that use it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ratv::companion::{
    self, AttentionState, ButtonState, ClientOptions, Event, HidCommand, MediaControlFlags,
    PairOptions,
};
use ratv::{Credentials, Error, ExposeSecret};
use ratv_codec::opack::{Encoder, Value};
use ratv_companion::message::{Message, MessageType};
use ratv_companion::{Connection, FrameType, pairing};
use ratv_hap::accessory::{PairSetupServer, PairVerifyServer, PairedController};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::net::TcpListener;

include!("close.rs");
include!("watched.rs");

/// A stream of the fake device: in memory or TCP.
trait DeviceIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}

impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> DeviceIo for T {}

// Same as the fake MRP device, so one set of credentials works for both.
const DEVICE_ID: &[u8] = b"58:55:CA:00:00:02";
const DEVICE_LTSK: [u8; 32] = [0x42; 32];
/// Starts with 0, so a logged whole number cannot match it by chance.
const PIN: &str = "0428";

#[derive(Default, Debug)]
#[allow(clippy::struct_excessive_bools, reason = "test flags and results, not a state machine")]
struct Log {
    hid: Vec<(i64, i64)>,
    /// Codes of the `_mcc` and `MediaControlCommand` media commands, without
    /// volume reads and changes. `media_forms` has the form of each.
    media: Vec<i64>,
    /// Form of each entry of `media`, in the same order.
    media_forms: Vec<MediaForm>,
    /// `_skpS` or `MessageKeySkipSeconds` of the last media command that had
    /// the key.
    #[allow(dead_code, reason = "each test file reads only some of these")]
    skip: Option<f64>,
    /// Request name (`LaunchApp` or `_launchApp`) and bundle id or URL of
    /// each launch request, in the order read. A request that the device
    /// answers with an error or not at all is in the list too.
    #[allow(dead_code, reason = "each test file reads only some of these")]
    launches: Vec<(&'static str, String)>,
    /// Each `FetchLaunchableApplicationsEvent` request, in the order read,
    /// also one that the device does not answer.
    #[allow(dead_code, reason = "each test file reads only some of these")]
    app_requests: Vec<AppRequest>,
    /// Apps of the device, in the order of their index: [`default_apps`]
    /// when `None`. Used by [`AppFetch::List`] and [`AppFetch::TwoEntries`].
    apps: Option<Vec<DeviceApp>>,
    /// How the device answers `FetchLaunchableApplicationsEvent` with
    /// content. A test can change it after the connect.
    app_fetch: AppFetch,
    /// How the device answers `LaunchApp`. A test can change it after the
    /// connect.
    launch_app: LaunchAppAnswer,
    /// The device adds a `LaunchApp` request to `launches`, then waits until
    /// `send_launch_app` is set, then answers by `launch_app` as it is at
    /// the time of the request. The session reads no other message while it
    /// waits.
    hold_launch_app: bool,
    /// See `hold_launch_app`.
    send_launch_app: bool,
    account: Option<String>,
    /// `_vol` or `MessageKeyVolume` of the last volume change (command 6).
    volume: Option<f64>,
    /// Form of each volume read (command 5), in the order read.
    #[allow(dead_code, reason = "each test file reads only some of these")]
    volume_reads: Vec<MediaForm>,
    /// `_vol` or `MessageKeyVolume` in the volume reply; 0.25 when `None`.
    reply_volume: Option<f64>,
    session_stopped: bool,
    /// The client closed its side of the session. Set before the device
    /// closes its side.
    client_closed: bool,
    /// `_hidT` events as (x, y, phase).
    touches: Vec<(i64, i64, i64)>,
    /// `_ns` of each `_hidT` event, in the order of `touches`.
    touch_times: Vec<i64>,
    /// Siri messages in order: `click`, `down` and `up` for a Siri key
    /// message with `_hBtS` 0, 1 and 2, `start`, `stop`, or the packet sizes
    /// of an audio event. Also `menu` for a Menu key press and `menu click`
    /// for a Menu key message with `_hBtS` 0, which end a Siri session.
    siri: Vec<String>,
    /// `_pttEligible` of each Siri start and stop.
    siri_ptt: Vec<Option<bool>>,
    /// Level of each audio event.
    siri_levels: Vec<f64>,
    /// Set before connecting: Siri is off in the device settings.
    siri_off: bool,
    /// How the device answers `FetchSiriStatus`.
    siri_fetch: SiriFetch,
    /// Number of `FetchSiriStatus` requests.
    siri_fetches: usize,
    /// Sends a `SiriStatus` event that says off before it handles the next
    /// message. Taken when sent.
    siri_off_event: bool,
    /// How the device answers `_siriStart`.
    siri_start: SiriStartAnswer,
    /// Answers the Siri key message with this `_hBtS` with an error.
    siri_key_error: Option<i64>,
    /// Does not answer the click and the press of the Siri key.
    siri_key_silent: bool,
    /// Answers `_siriStop` with an error.
    siri_stop_error: bool,
    /// Does not answer `FetchCurrentNowPlayingInfoEvent`.
    no_now_playing: bool,
    /// Answers `FetchCurrentNowPlayingInfoEvent` with an error.
    fail_now_playing: bool,
    /// Answers `FetchCurrentNowPlayingInfoEvent` without a now playing event.
    silent_now_playing: bool,
    /// Number of `FetchCurrentNowPlayingInfoEvent` requests.
    now_playing_fetches: usize,
    /// Sends a now playing event that cannot be read before the answer to
    /// `FetchCurrentNowPlayingInfoEvent`, and one before the answer to
    /// `FetchUserAccountsEvent`, empty unless `late_title`.
    late_now_playing: bool,
    /// With `late_now_playing`: the event before the answer to
    /// `FetchUserAccountsEvent` has a title.
    late_title: bool,
    /// Sends the `SupportedActions` event that answers
    /// `FetchSupportedActionsEvent` only before the answer to
    /// `FetchUserAccountsEvent`, followed by a second one for a screen change.
    late_screen: bool,
    /// Does not answer `_sessionStop`.
    no_stop_reply: bool,
    /// Sends a power state event with this state (1 is asleep) before it
    /// handles the next message, as when another remote puts the device to
    /// sleep.
    status_event: Option<i64>,
    /// On a Menu press, sends a power state event with this state before the
    /// answer, as when the device changes state during the press.
    menu_event: Option<i64>,
    /// Answers a Menu press with an error.
    menu_error: bool,
    /// After the answer to the Menu release, sends an idle power state event
    /// that a test can wait for, waits until `send_paused` is set, then sends
    /// a now playing event that says paused, as when the paused item becomes
    /// known after the wake. Its title is the one of the fake MRP item, so the
    /// merge uses its state.
    menu_paused: bool,
    /// See `menu_paused`.
    send_paused: bool,
    /// Does not answer a Menu press.
    hold_menu: bool,
    /// Key events as (`_hidC`, `_hBtS`) whose answer the device holds until
    /// the test releases it with [`Held::Key`], see [`Log::release`]. The
    /// held answer is the one that the other options give. The four lists
    /// of key events come before the options of the Menu key and of the
    /// Siri key.
    held_keys: Vec<(i64, i64)>,
    /// Key events as (`_hidC`, `_hBtS`) that the device answers with an
    /// error. The error code is -6700 minus `_hBtS`, so a test can tell
    /// the answer to a down event (-6701) from the one to an up event
    /// (-6702).
    error_keys: Vec<(i64, i64)>,
    /// Key events as (`_hidC`, `_hBtS`) that the device does not answer.
    /// Comes before `error_keys` and `held_keys`.
    silent_keys: Vec<(i64, i64)>,
    /// Key events as (`_hidC`, `_hBtS`) at which the device closes the
    /// connection, without an answer. Comes before the three other lists.
    /// This close of the device is not counted in `closes`.
    close_keys: Vec<(i64, i64)>,
    /// Does not answer `FetchAttentionState`.
    no_attention: bool,
    /// Number of `FetchAttentionState` requests.
    attention_fetches: usize,
    /// Answers the next `FetchAttentionState` with an error.
    fail_attention: bool,
    /// `state` in the answer to the next `FetchAttentionState`, before
    /// `attention` is used.
    attention_once: Option<i64>,
    /// `_i` and `_pubID` of the last `_systemInfo` request.
    system_ids: Option<(String, String)>,
    /// Answers `_systemInfo` with an error.
    fail_system_info: bool,
    /// `state` in the answer to `FetchAttentionState`: 3 (awake) when `None`.
    attention: Option<i64>,
    /// The now playing event that answers `FetchCurrentNowPlayingInfoEvent`
    /// says paused.
    paused: bool,
    /// `_mcF` in the `_iMC` event that answers `_interest`, and
    /// `MediaControlFlags` in the answer to `FetchMediaControlStatus`: 0x103
    /// when `None`.
    media_flags: Option<i64>,
    /// How the device answers `FetchMediaControlStatus`, at connect and
    /// later. A test can change it after the connect.
    media_fetch: MediaFetch,
    /// Number of `FetchMediaControlStatus` requests that the device leaves
    /// without an answer before it uses `media_fetch`. Each such request
    /// lowers it by one. A test can set it after the connect.
    silent_media_fetches: usize,
    /// How the device answers `MediaControlCommand`. A test can change it
    /// after the connect.
    media_command: MediaCommandAnswer,
    /// Media control events that the device sends at once, in this order.
    /// The open session that sees them first takes and sends them all, also
    /// when it did not register their names.
    media_events: Vec<MediaEvent>,
    /// Media control events that the device sends before it answers or
    /// holds the next `FetchMediaControlStatus`, in this order. Taken when
    /// sent. A fetch without an answer leaves them.
    media_events_before_fetch: Vec<MediaEvent>,
    /// Media control events that the device sends right after the next
    /// answer to `FetchMediaControlStatus` that it sends, in this order.
    /// Taken when sent. A held answer counts when it is released.
    media_events_after_fetch: Vec<MediaEvent>,
    /// The device releases this held answer, as [`Log::release`] does, after
    /// it sent the next answer to `FetchMediaControlStatus` and the events
    /// of `media_events_after_fetch`. Taken when used. With the matching
    /// option set to hold that answer, a call that waits for it returns
    /// after the client got the fetch answer and those events.
    release_after_media_fetch: Option<Held>,
    /// Turns off the checks of `_mcc` and `MediaControlCommand` that
    /// [`ConnectFetch`] lists, for a test that sends its own requests.
    no_media_command_checks: bool,
    /// Number of `_interest` events.
    interests: usize,
    /// `_tiD` in the answer to `_tiStart`, if set. Else the archive of the
    /// focused text field.
    text_data: Option<Vec<u8>>,
    /// The answer to `_tiStart` has no `_tiD`: no text field has focus.
    no_text_field: bool,
    /// Sent before the device handles the next message, as an OPACK string
    /// that is no message. Taken when sent.
    invalid_payload: Option<String>,
    /// How the client closed its sessions.
    closes: ClientCloses,
    /// What the device read from the client.
    seen: Seen,
    /// How the device answers `TVRCSessionStart`.
    tv_remote_start: Answer,
    /// How the device answers `_touchStart`.
    touch_start: TouchStartAnswer,
    /// How the device answers `_tiStart`. A test can change it after the
    /// connect. `Answer::Accept` and `Answer::Held` use `text_data` and
    /// `no_text_field` as they are when the request comes.
    text_start: Answer,
    /// How the device answers `_sessionStart`.
    session_start: SessionStartAnswer,
    /// With `fail_system_info`: the error answer to `_systemInfo` is sent
    /// only after the device answered `_tiStart`, also when that answer was
    /// held. No error answer is sent while `_tiStart` has no answer.
    late_system_info_error: bool,
    /// Answers none of `TVRCSessionStop`, `_tiStop`, `_touchStop` and
    /// `_sessionStop`.
    silent_close: bool,
    /// Closes the connection when it gets `TVRCSessionStop`, without an
    /// answer. This close of the device is not counted in `closes`.
    close_on_tv_remote_stop: bool,
    /// Answers that the device holds, with their session (see
    /// [`Seen::connections`]), in the order of their requests. Dropped when
    /// the session ends. See [`Log::release`].
    held: Vec<(usize, Held, Vec<u8>)>,
    /// Held answers that the test released. A release for an answer that
    /// is not held yet waits for it.
    released: Vec<Held>,
    /// Requests that the device sends at once, in this order, on an open
    /// session. Taken when sent.
    device_requests: Vec<DeviceRequest>,
    /// Focused text field of the device. All sessions share it.
    text_field: DeviceText,
    /// Text operation of each `_tiC` event of the client, in the order read.
    text_operations: Vec<TextOperation>,
    /// Answers to `_tiStart` by request number: the entry `(2, answer)` is
    /// the answer to the second `_tiStart` of each session. A request
    /// without an entry gets the answer of `text_start`.
    text_start_answers: Vec<(usize, TextStart)>,
    /// Number of `_tiStart` requests, of all sessions.
    text_starts: usize,
    /// Number of `_tiStop` requests, of all sessions.
    text_stops: usize,
    /// Text events that the device sends at once, in this order. The open
    /// session that sees them first takes them all. It sends each event
    /// whose name it registered and has not removed, see
    /// [`Seen::registered`], and drops the others.
    text_events: Vec<TextEvent>,
    /// `_i` of each text event that the device sent, in the order sent.
    sent_text_events: Vec<&'static str>,
    /// After each `_tiC` event of the client, the device sends a `_tiC`
    /// event with its text field and the session UUID of that event, if the
    /// session registered `_tiC`.
    echo_text_changes: bool,
    /// `_sv` in the answer to `_systemInfo`. `None` leaves the key out. Read when each request
    /// comes, so a test can change it between two connects.
    source_version: Option<Value<'static>>,
    /// Content of each `ToggleCaptions` request, in the order read: `Value::Null` for a request
    /// without content. A request that the device answers with an error or not at all is in the
    /// list too.
    #[allow(dead_code, reason = "each test file reads only some of these")]
    toggle_captions: Vec<Value<'static>>,
    /// How the device answers `ToggleCaptions`. A test can change it after the connect.
    toggle_captions_answer: CaptionsAnswer,
    /// Setting of each media command 13, in the order read and in both forms: the name of its
    /// setting key (`_mcs` or `MediaCaptionSetting`) and the value of that key, or `None` for a
    /// command with neither key. The key of the form of the command comes first when it has
    /// both. `media` and `media_forms` have the command too.
    #[allow(dead_code, reason = "each test file reads only some of these")]
    caption_settings: Vec<Option<(&'static str, Value<'static>)>>,
    /// Answers media command 13 with the no-handler error, in both forms. The device logs the
    /// command first. In the status form `media_command` is used when it is not
    /// [`MediaCommandAnswer::Accept`].
    caption_command_error: bool,
    /// `captionsEnabled` in the now playing event that answers
    /// `FetchCurrentNowPlayingInfoEvent`. `None` leaves the key out.
    now_playing_captions: Option<bool>,
    /// Now playing events that the device sends at once, in this order, each with this
    /// `captionsEnabled`, the title "Nocturne" and the state of `paused`. The open session that
    /// sees them first takes and sends them all, also when it did not register the event.
    captions_events: Vec<bool>,
}

/// Names that an `_interest` event of the client can have, see [`interest`],
/// which has one more rule for `_iMC`.
const REGISTERED_EVENTS: [&str; 10] = [
    "MediaControlStatus",
    "_iMC",
    "SiriStatus",
    "TVSystemStatus",
    "SystemStatus",
    "SupportedActions",
    "NowPlayingInfo",
    "_tiStarted",
    "_tiStopped",
    "_tiC",
];

/// Names of the text events of the device.
const TEXT_EVENTS: [&str; 3] = ["_tiStarted", "_tiStopped", "_tiC"];

/// Session UUID in the payloads that the device builds from its text field.
const TEXT_SESSION_UUID: [u8; 16] = [7; 16];

/// `flags` in `tiTraits` of a `_tiD` archive for a field that is not secure,
/// as tvOS 27.3 sends them for a search field.
const TEXT_FLAGS: i64 = 0x5480_4a86;

/// Bit of the secure flag in `flags` when `version` of `tiTraits` is 2.
const TEXT_SECURE_FLAG: i64 = 0x0100_0000;

/// `_i` in the content of the answer to `_touchStart`: the touch id.
const TOUCH_ID: i64 = 0x2A51;

/// What the fake device read from the client, for the checks of a test.
#[derive(Default, Debug)]
#[allow(dead_code, reason = "each test file reads only some of these")]
struct Seen {
    /// Number of client sessions after pair-verify.
    connections: usize,
    /// Each message after pair-verify, in the order read.
    messages: Vec<Received>,
    /// Content of each `_systemInfo` request.
    system_infos: Vec<Value<'static>>,
    /// Content of each `_sessionStart` request.
    session_starts: Vec<Value<'static>>,
    /// Content of each `_sessionStop` request.
    session_stops: Vec<Value<'static>>,
    /// `_i` in the content of each `_touchStop` request, if any.
    touch_stops: Vec<Option<Value<'static>>>,
    /// `_x` of each response of the client, which must be the no-handler
    /// answer to a request of the device.
    no_handler_replies: Vec<i64>,
    /// Index in `messages` of each `FetchMediaControlStatus` request, of all
    /// sessions. Its length is the number of these requests.
    media_fetches: Vec<usize>,
}

#[allow(dead_code, reason = "each test file reads only some of these")]
impl Seen {
    /// [`Received::label`] of each message, in the order read.
    fn labels(&self) -> Vec<String> {
        self.messages.iter().map(Received::label).collect()
    }

    /// Whether the session `connection` registered the event `name` with
    /// `_interest` and has not removed it.
    fn registered(&self, connection: usize, name: &str) -> bool {
        let has = |names: Option<&[String]>| names.is_some_and(|n| n.iter().any(|n| n == name));
        self.messages
            .iter()
            .rev()
            .filter(|m| m.connection == connection)
            .find_map(|m| {
                if has(m.register.as_deref()) {
                    Some(true)
                } else if has(m.deregister.as_deref()) {
                    Some(false)
                } else {
                    None
                }
            })
            .unwrap_or(false)
    }
}

/// A message that the fake device read from the client.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code, reason = "each test file reads only some of these")]
struct Received {
    /// The session, see [`Seen::connections`].
    connection: usize,
    /// `_i`. Empty for a message without one, as a response.
    id: String,
    /// `_t`.
    kind: Option<MessageType>,
    /// `_x`.
    xid: Option<i64>,
    /// `_btHP` of the message, not of its content.
    bt_hp: Option<Value<'static>>,
    /// Names in `_regEvents` of an `_interest` event. `None` without the
    /// key or for another message.
    register: Option<Vec<String>>,
    /// Names in `_deregEvents` of an `_interest` event, as for `register`.
    deregister: Option<Vec<String>>,
}

impl Received {
    /// The identifier, `response` for a message without one. An `_interest`
    /// event adds each registered name with `+` and each removed name with
    /// `-`, for example `_interest +_iMC`.
    fn label(&self) -> String {
        let mut label = if self.id.is_empty() {
            "response".to_owned()
        } else {
            self.id.clone()
        };
        let names = [("+", &self.register), ("-", &self.deregister)];
        for (sign, names) in names {
            for name in names.iter().flatten() {
                label.push(' ');
                label.push_str(sign);
                label.push_str(name);
            }
        }
        label
    }
}

/// Answer of the fake device to a request of the start.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum Answer {
    /// The answer of a device that knows the request.
    #[default]
    Accept,
    /// The no-handler error.
    Refuse,
    /// No answer.
    Silent,
    /// The answer is held until the test releases it, see [`Log::release`].
    Held,
}

/// Answer of the fake device to `_touchStart`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum TouchStartAnswer {
    /// `_i` [`TOUCH_ID`] in the content.
    #[default]
    Id,
    /// An empty content.
    NoId,
    /// No answer.
    Silent,
    /// The answer with the id is held until the test releases it, see
    /// [`Log::release`].
    Held,
}

/// Answer of the fake device to `_sessionStart`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum SessionStartAnswer {
    /// `_sid` 77 in the content.
    #[default]
    Id,
    /// An empty content.
    NoId,
    /// The answer with the id is held until the test releases it, see
    /// [`Log::release`].
    Held,
    /// The no-handler error.
    Error,
}

/// An answer that the fake device can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum Held {
    /// The answer to `_sessionStart`.
    Session,
    /// The answer to `TVRCSessionStart`.
    TvRemote,
    /// The answer to `_touchStart`.
    Touch,
    /// The answer to `_tiStart`.
    Text,
    /// The answer to the key event with this `_hidC` and `_hBtS`, see
    /// [`Log::held_keys`].
    Key(i64, i64),
    /// The answers to `FetchMediaControlStatus` that the device holds, see
    /// [`MediaFetch::Late`]. One release sends all of them, in the order of
    /// their requests.
    MediaFetch,
}

/// Media control form of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum MediaForm {
    /// The status form: the request `MediaControlCommand` and the event
    /// `MediaControlStatus`.
    Status,
    /// The legacy form: the request `_mcc` and the event `_iMC`.
    Legacy,
}

/// Answer of the fake device to `FetchMediaControlStatus`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum MediaFetch {
    /// `MediaControlFlags` in the content, as an integer with the value of
    /// [`Log::media_flags`].
    #[default]
    Flags,
    /// An empty content.
    NoFlags,
    /// The no-handler error.
    Refuse,
    /// Another error: code -6705, with a message and no domain.
    Error,
    /// The answer of `Flags`, with the flags of the time of the request,
    /// held until the test releases it with [`Held::MediaFetch`], see
    /// [`Log::release`]. The device can hold more than one.
    Late,
    /// No answer.
    Silent,
}

/// A `FetchLaunchableApplicationsEvent` request that the fake device read,
/// see [`Log::app_requests`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file reads only some of these")]
enum AppRequest {
    /// The request with empty content.
    EmptyContent,
    /// The request with content.
    Range {
        /// `AppRangeStartingIndexKey`, as sent.
        start: String,
        /// `AppRangeCountKey`, as sent.
        count: String,
    },
}

/// An app of the fake device, see [`Log::apps`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
struct DeviceApp {
    /// Key of the entry in `AppInfos`.
    bundle_id: String,
    /// `LocalizedAppName`.
    name: String,
    /// `ImageKey`. `None` leaves the key out.
    image: Option<Vec<u8>>,
    /// `ApplicationTypeKey`. `None` leaves the key out.
    app_type: Option<i64>,
    /// `ApplicationGenreKey`. `None` leaves the key out.
    genre: Option<i64>,
}

/// Image of the first app of [`default_apps`]: the PNG signature and four
/// more bytes. It is no full PNG image.
const DEFAULT_APP_IMAGE: [u8; 12] = [
    0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', 1, 2, 3, 4,
];

/// The apps of the fake device when [`Log::apps`] is `None`: one with an
/// image, a type and a genre, then one with only a name.
fn default_apps() -> Vec<DeviceApp> {
    vec![
        DeviceApp {
            bundle_id: "com.netflix.Netflix".to_owned(),
            name: "Netflix".to_owned(),
            image: Some(DEFAULT_APP_IMAGE.to_vec()),
            app_type: Some(2),
            genre: Some(17),
        },
        DeviceApp {
            bundle_id: "com.apple.TVSettings".to_owned(),
            name: "Settings".to_owned(),
            image: None,
            app_type: None,
            genre: None,
        },
    ]
}

/// Answer of the fake device to `FetchLaunchableApplicationsEvent` with
/// content. The request with empty content always gets the answer of
/// bundle id to name.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum AppFetch {
    /// `AppInfos` with the apps of [`Log::apps`] from the start index, at
    /// most as many as the count and none past the end of the list, and
    /// `AppCountKey` with the length of the list.
    #[default]
    List,
    /// The answer to the request with empty content: bundle id to name.
    Names,
    /// `AppInfos` with the first two apps of [`Log::apps`], for each start
    /// and count, and `AppCountKey` with the length of the list.
    TwoEntries,
    /// An error: code -6705, with a message and no domain.
    Error,
    /// No answer.
    Silent,
}

/// Answer of the fake device to `LaunchApp`. The device adds the request to
/// [`Log::launches`] with each answer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum LaunchAppAnswer {
    /// An empty content for every bundle id, as a real device. The device
    /// then ends the session, as after `_launchApp`.
    #[default]
    Accept,
    /// The no-handler error.
    Refuse,
    /// Another error: code -6727, with a message and no domain.
    Error,
    /// No answer.
    Silent,
}

/// Answer of the fake device to `ToggleCaptions`. The device adds the request to
/// [`Log::toggle_captions`] with each answer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum CaptionsAnswer {
    /// An empty content, as a real device.
    #[default]
    Accept,
    /// The no-handler error.
    Error,
    /// No answer.
    Silent,
}

/// Answer of the fake device to `MediaControlCommand`. The device logs the
/// command and stores its values with each answer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum MediaCommandAnswer {
    /// The answer that `_mcc` gets: the volume for command 5, else an empty
    /// content.
    #[default]
    Accept,
    /// An error: code -6705, with a message.
    Error,
    /// No answer.
    Silent,
}

/// A media control flags event that the fake device sends on request of a
/// test, see [`Log::media_events`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
struct MediaEvent {
    /// `MediaControlStatus` with the key `MediaControlFlags`, or `_iMC` with
    /// the key `_mcF`.
    form: MediaForm,
    /// The flags. `None` leaves the key out.
    flags: Option<i64>,
}

/// How the fake device answered the fetch of the connect: the first
/// `FetchMediaControlStatus` of a session. The device answered it in time
/// when it sent an answer without an error at once: an error answer, no
/// answer and a held answer ([`MediaFetch::Late`]) do not count.
///
/// The media control checks use this state of the session. The device
/// fails the test when:
/// - an `_interest` event registers or removes `_iMC`, and the session had
///   no fetch of the connect or the device answered it in time;
/// - a `_mcc` request comes and the device answered the fetch of the
///   connect in time;
/// - a `MediaControlCommand` request comes and the device did not answer
///   the fetch of the connect in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectFetch {
    /// The session had no such request.
    NotSeen,
    /// With an answer without an error, sent at once.
    InTime,
    /// With an error, not at all, or with a held answer.
    NotInTime,
}

/// A request that the fake device sends on its own: `_t` 2, `_btHP` false
/// and an empty content, as a real device sends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
struct DeviceRequest {
    /// `_i`.
    id: &'static str,
    /// `_x`. `None` leaves it out; a value above `u32::MAX` does not fit
    /// in a transaction id. Use an `_x` other than 2, which
    /// [`SIRI_ENDPOINT`] uses.
    xid: Option<i64>,
}

#[allow(dead_code, reason = "each test file uses only some of these")]
impl Log {
    /// Makes the device send the held answer of `which` now, or right
    /// after it holds one.
    fn release(&mut self, which: Held) {
        self.released.push(which);
    }

    /// Whether a device request, a text event, a media control event or a
    /// now playing event of `captions_events` waits, or a released answer is
    /// held for the session `connection`.
    fn has_work(&self, connection: usize) -> bool {
        !self.device_requests.is_empty()
            || !self.text_events.is_empty()
            || !self.media_events.is_empty()
            || !self.captions_events.is_empty()
            || self.released.iter().any(|w| {
                self.held
                    .iter()
                    .any(|(c, h, _)| *c == connection && h == w)
            })
    }
}

/// Answer of the fake device to `FetchSiriStatus`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum SiriFetch {
    /// The Siri info as the content, with the value of `Log::siri_off`.
    #[default]
    Same,
    /// Siri is on, with the Siri info as the content.
    On,
    /// Siri is off, with the Siri info in a `_siriInfo` field.
    Off,
    /// An empty dictionary, which has no Siri info.
    Empty,
    /// An error.
    Error,
    /// No answer.
    Silent,
}

/// Answer of the fake device to `_siriStart`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum SiriStartAnswer {
    /// An empty response.
    #[default]
    Accept,
    /// An error.
    Refuse,
    /// No answer.
    Silent,
    /// An error, sent when the Siri key up arrives, before the answer to
    /// the key up.
    RefuseAtKeyUp,
}

/// Value of an integer key in an OPACK dictionary.
fn int_key<'v>(v: &'v Value<'_>, key: i64) -> Option<&'v Value<'v>> {
    v.as_dict()?
        .iter()
        .find(|(k, _)| k.as_i64() == Some(key))
        .map(|(_, v)| v)
}

/// The `_siriEndpoint` request that the device sends when it stops listening.
const SIRI_ENDPOINT: DeviceRequest = DeviceRequest {
    id: "_siriEndpoint",
    xid: Some(2),
};

impl DeviceRequest {
    /// The request on the wire.
    fn encode(self) -> Vec<u8> {
        let mut out = Vec::new();
        Encoder::new(&mut out).dict(4 + usize::from(self.xid.is_some()), |e| {
            e.str("_i").str(self.id);
            if let Some(xid) = self.xid {
                e.str("_x").int(xid);
            }
            e.str("_t").int(MessageType::Request as i64);
            e.str("_c").dict(0, |_| {});
            e.str("_btHP").bool(false);
        });
        out
    }
}

/// Checks a `_siA` event and returns its packet sizes, like `3+2`, and its
/// level.
fn siri_audio(msg: &Message<'_>) -> (String, f64) {
    let c = msg.content().unwrap();
    let data = int_key(c, 3).and_then(Value::as_bytes).unwrap();
    // A float, not an integer.
    let Some(&Value::Float(level)) = int_key(c, 4) else {
        panic!("no float level in {c:?}");
    };
    let mut offset = 0;
    let mut sizes = Vec::new();
    for p in int_key(c, 5).and_then(Value::as_array).unwrap() {
        let size = int_key(p, 1).and_then(Value::as_i64).unwrap();
        assert_eq!(int_key(p, 2).and_then(Value::as_i64), Some(offset));
        offset += size;
        sizes.push(size.to_string());
    }
    assert_eq!(usize::try_from(offset).unwrap(), data.len());
    (sizes.join("+"), level)
}

/// Focused text field of the fake device.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeviceText {
    /// Text before the cursor.
    before: String,
    /// Text after the cursor.
    after: String,
    /// `title` in the document traits.
    title: String,
    /// Secure flag in the document traits: true for a password field.
    secure: bool,
}

impl Default for DeviceText {
    fn default() -> Self {
        Self {
            before: "hel".into(),
            after: String::new(),
            title: "Search".into(),
            secure: false,
        }
    }
}

/// A text in the document state of a [`DevicePayload`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum Text {
    /// The key is left out.
    Missing,
    /// `$null`.
    Null,
    /// The text.
    Set(String),
}

/// `_tiD` of a [`DevicePayload`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum PayloadData {
    /// No `_tiD`.
    Missing,
    /// Bytes that are not a binary plist.
    NotPlist,
    /// The archive with the parts of the payload.
    Archive,
}

/// Document state in the archive of a [`DevicePayload`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeviceDocument {
    /// `contextBeforeInput`.
    before: Text,
    /// `contextAfterInput`.
    after: Text,
}

/// Document traits in the archive of a [`DevicePayload`]. `None` leaves a
/// key out.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DeviceTraits {
    /// `prompt`.
    prompt: Option<String>,
    /// `title`.
    title: Option<String>,
    /// The secure flag: `tiTraits` with `version` 2 and with
    /// [`TEXT_SECURE_FLAG`] in `flags`. `None` leaves `tiTraits` out.
    secure: Option<bool>,
}

/// `_tiV` and `_tiD` of a `_tiStart` answer or of a text event of the fake
/// device, as a test chooses them. [`DevicePayload::of`] gives every part;
/// a test changes the fields that it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DevicePayload {
    /// `_tiV`. `None` leaves it out.
    version: Option<i64>,
    /// `_tiD`. The three fields below are used only with
    /// [`PayloadData::Archive`].
    data: PayloadData,
    /// `sessionUUID`, of any length. `None` leaves it out.
    uuid: Option<Vec<u8>>,
    /// `documentState`. `None` leaves it out.
    document: Option<DeviceDocument>,
    /// `documentTraits`. `None` leaves it out.
    traits: Option<DeviceTraits>,
}

#[allow(dead_code, reason = "each test file uses only some of these")]
impl DevicePayload {
    /// No `_tiV` and no `_tiD`.
    const EMPTY: Self = Self {
        version: None,
        data: PayloadData::Missing,
        uuid: None,
        document: None,
        traits: None,
    };

    /// The payload of `field` with every part: `_tiV` 1,
    /// [`TEXT_SESSION_UUID`], both texts, the title as `title` and the
    /// secure flag.
    fn of(field: &DeviceText) -> Self {
        Self {
            version: Some(1),
            data: PayloadData::Archive,
            uuid: Some(TEXT_SESSION_UUID.to_vec()),
            document: Some(DeviceDocument {
                before: Text::Set(field.before.clone()),
                after: Text::Set(field.after.clone()),
            }),
            traits: Some(DeviceTraits {
                prompt: None,
                title: Some(field.title.clone()),
                secure: Some(field.secure),
            }),
        }
    }

    /// The `_tiD` archive with the parts of the payload, in the form that
    /// tvOS sends.
    fn archive(&self) -> Vec<u8> {
        use ratv_codec::bplist::Value as P;
        let mut objects = vec![P::from("$null")];
        let mut top = Vec::new();
        if let Some(uuid) = &self.uuid {
            let uuid = archive_object(&mut objects, P::from(uuid.as_slice()));
            top.push(("sessionUUID".into(), uuid));
        }
        if let Some(document) = &self.document {
            let mut texts = Vec::new();
            for (key, text) in [
                ("contextBeforeInput", &document.before),
                ("contextAfterInput", &document.after),
            ] {
                let text = match text {
                    Text::Missing => continue,
                    Text::Null => P::Uid(0),
                    Text::Set(text) => archive_object(&mut objects, P::from(text.as_str())),
                };
                texts.push((key.into(), text));
            }
            let texts = archive_object(&mut objects, P::Dict(texts));
            let state = P::Dict(vec![("docSt".into(), texts)]);
            let state = archive_object(&mut objects, state);
            top.push(("documentState".into(), state));
        }
        if let Some(traits) = &self.traits {
            let mut dict = Vec::new();
            for (key, text) in [("prompt", &traits.prompt), ("title", &traits.title)] {
                if let Some(text) = text {
                    let text = archive_object(&mut objects, P::from(text.as_str()));
                    dict.push((key.into(), text));
                }
            }
            if let Some(secure) = traits.secure {
                let flags = TEXT_FLAGS | if secure { TEXT_SECURE_FLAG } else { 0 };
                let ti = P::Dict(vec![
                    ("version".into(), P::from(2)),
                    ("flags".into(), P::from(flags)),
                ]);
                dict.push(("tiTraits".into(), archive_object(&mut objects, ti)));
            }
            let traits = archive_object(&mut objects, P::Dict(dict));
            top.push(("documentTraits".into(), traits));
        }
        P::Dict(vec![
            ("$top".into(), P::Dict(top)),
            ("$objects".into(), P::Array(objects)),
        ])
        .encode()
    }

    /// Writes the content of a message with this payload.
    fn content(&self, e: &mut Encoder<'_>) {
        let data = match self.data {
            PayloadData::Missing => None,
            PayloadData::NotPlist => Some(b"not a plist".to_vec()),
            PayloadData::Archive => Some(self.archive()),
        };
        let len = usize::from(self.version.is_some()) + usize::from(data.is_some());
        e.dict(len, |e| {
            if let Some(version) = self.version {
                e.str("_tiV").int(version);
            }
            if let Some(data) = &data {
                e.str("_tiD").data(data);
            }
        });
    }
}

/// Adds `value` to the objects of a keyed archive. Returns the reference to
/// it.
fn archive_object<'a>(
    objects: &mut Vec<ratv_codec::bplist::Value<'a>>,
    value: ratv_codec::bplist::Value<'a>,
) -> ratv_codec::bplist::Value<'a> {
    objects.push(value);
    ratv_codec::bplist::Value::Uid(u64::try_from(objects.len()).unwrap() - 1)
}

/// Session UUID of a `_tiD` archive, if it has one of 16 bytes.
fn archive_uuid(data: &[u8]) -> Option<[u8; 16]> {
    use ratv_codec::bplist;
    let archive = bplist::decode(data).ok()?;
    let objects = archive.get("$objects")?.as_array()?;
    let uuid = bplist::resolve(objects, archive.get("$top")?.get("sessionUUID")?)?;
    uuid.as_bytes()?.try_into().ok()
}

/// A text event of the device with `payload` as its content.
fn text_event(id: &str, payload: &DevicePayload) -> Vec<u8> {
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str(id);
        e.str("_x").int(7);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c");
        payload.content(e);
    });
    ev
}

/// A text event that the fake device sends on its own, see
/// [`Log::text_events`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct TextEvent {
    /// `_i`: a name from [`TEXT_EVENTS`].
    id: &'static str,
    /// The content.
    payload: DevicePayload,
}

/// Answer of the fake device to one `_tiStart`, see
/// [`Log::text_start_answers`].
///
/// An answer without an error that the device sends counts as in time,
/// unless `late` is set. The device does not know the limit of the client,
/// so a test sets `late` when the answer comes after that limit. The device
/// fails the test when a `_tiStart` comes after one that it answered in
/// time without an error.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code, reason = "each test file uses only some of these")]
enum TextStart {
    /// The answer with this payload.
    Payload(DevicePayload),
    /// The no-handler error.
    Error,
    /// The answer with this payload, sent `delay` after the request.
    Delayed {
        payload: DevicePayload,
        delay: Duration,
        late: bool,
    },
    /// The answer with this payload, held until the test releases it with
    /// [`Held::Text`], see [`Log::release`].
    Held { payload: DevicePayload, late: bool },
    /// No answer.
    Silent,
}

/// The text operation of a `_tiC` event of the client. `None` if the
/// archive does not have the key.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TextOperation {
    /// `deletionCount`.
    delete: Option<i64>,
    /// `insertionText`.
    insert: Option<String>,
    /// `sourceRevision`.
    revision: Option<i64>,
    /// `isExplicitAutoFillInvocation`.
    explicit_autofill: Option<bool>,
    /// `isAutoFillTextOperation`.
    autofill: Option<bool>,
}

/// Text input state of one session of the fake device.
#[derive(Default)]
struct TextState {
    /// Session UUID of the last payload that the device sent with one of
    /// 16 bytes.
    uuid: Option<[u8; 16]>,
    /// Number of `_tiStart` requests.
    starts: usize,
    /// `_x` of each `_tiStart` whose answer is not sent yet and counts as in
    /// time and without an error.
    in_time: Vec<u32>,
    /// The device sent an answer to `_tiStart` in time and without an error.
    started: bool,
    /// The device read `TVRCSessionStop`: the client closes the session.
    closing: bool,
    /// Answers to `_tiStart` that the device sends at these times.
    delayed: Vec<(tokio::time::Instant, Vec<u8>)>,
}

impl TextState {
    /// Notes a `_tiStart` answer or a text event that the device sent.
    fn sent(&mut self, message: &[u8]) {
        let msg = Message::decode(message).unwrap();
        if msg.kind() == Some(MessageType::Response)
            && let Some(xid) = msg.xid()
            && let Some(at) = self.in_time.iter().position(|x| *x == xid)
        {
            self.in_time.swap_remove(at);
            self.started = true;
        }
        let data = msg.field("_tiD").and_then(Value::as_bytes);
        if let Some(uuid) = data.and_then(archive_uuid) {
            self.uuid = Some(uuid);
        }
    }

    /// Time of the first answer in `delayed`, if any.
    fn next_delayed(&self) -> Option<tokio::time::Instant> {
        self.delayed.iter().map(|(at, _)| *at).min()
    }

    /// Takes the answers in `delayed` whose time has come.
    fn take_delayed(&mut self) -> Vec<Vec<u8>> {
        let now = tokio::time::Instant::now();
        let due = self.delayed.extract_if(.., |(at, _)| *at <= now);
        due.map(|(_, answer)| answer).collect()
    }
}

/// Checks the archived `RTITextOperations` object of a `_tiC` event and
/// applies it to [`Log::text_field`]. `deletionCount` counts grapheme
/// clusters before the cursor; a count above their number deletes all of
/// them. Records the operation in [`Log::text_operations`].
///
/// Fails the test when the archive has `inputSourceState` or
/// `textToAssert`, and when `targetSessionUUID` is not `uuid`, the session
/// UUID of the last payload that the device sent with one of 16 bytes.
fn apply_text_operation(data: &[u8], uuid: Option<[u8; 16]>, log: &Watched<Log>) {
    use ratv_codec::bplist::{self, Value};
    use unicode_segmentation::UnicodeSegmentation;
    let v = bplist::decode(data).unwrap();
    let objects = v.get("$objects").and_then(Value::as_array).unwrap();
    let object = |v: &Value<'_>| -> Value<'static> {
        match v {
            Value::Uid(i) => objects[usize::try_from(*i).unwrap()].clone().into_owned(),
            other => other.clone().into_owned(),
        }
    };
    let ops = object(v.get("$top").unwrap().get("textOperations").unwrap());
    let target = object(ops.get("targetSessionUUID").unwrap());
    assert_eq!(
        target.get("NS.uuidbytes").and_then(Value::as_bytes),
        uuid.as_ref().map(<[u8; 16]>::as_slice),
        "targetSessionUUID"
    );
    assert!(ops.get("inputSourceState").is_none(), "inputSourceState");
    assert!(ops.get("textToAssert").is_none(), "textToAssert");
    let output = object(ops.get("keyboardOutput").unwrap());
    let insert = output.get("insertionText");
    let operation = TextOperation {
        delete: output.get("deletionCount").and_then(Value::as_i64),
        insert: insert.map(|text| object(text).as_str().unwrap().to_owned()),
        revision: ops.get("sourceRevision").and_then(Value::as_i64),
        explicit_autofill: ops
            .get("isExplicitAutoFillInvocation")
            .and_then(Value::as_bool),
        autofill: ops.get("isAutoFillTextOperation").and_then(Value::as_bool),
    };
    let count = usize::try_from(operation.delete.unwrap_or(0)).unwrap();
    // No check fails from here on, so the lock is not poisoned.
    let mut log = log.lock().unwrap();
    let field = &mut log.text_field;
    let graphemes = field.before.grapheme_indices(true).rev();
    let kept = graphemes
        .take(count)
        .last()
        .map_or(field.before.len(), |(at, _)| at);
    field.before.truncate(kept);
    if let Some(text) = &operation.insert {
        field.before.push_str(text);
    }
    log.text_operations.push(operation);
}

/// The next frame. `None` at the end of the stream, or after a read error
/// such as a reset.
async fn read_frame(s: &mut impl DeviceIo, conn: &mut Connection) -> Option<ratv_companion::Frame> {
    loop {
        if let Some(f) = conn.poll_frame().unwrap() {
            return Some(f);
        }
        if s.read_buf(conn.receive_buffer(4096)).await.unwrap_or(0) == 0 {
            return None;
        }
    }
}

/// Sends a frame. A write error is ignored: the client closed, and the next
/// read sees it.
async fn send(s: &mut impl DeviceIo, conn: &mut Connection, ty: FrameType, payload: &[u8]) {
    conn.send(ty, payload);
    let _ = s.write_all(&conn.take_transmit()).await;
}

fn pair_reply(tlv: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(1, |e| {
        e.str("_pd").data(tlv);
    });
    out
}

/// Fake device side of pair-setup. Returns the paired controller.
async fn device_pair_setup(s: DuplexStream) -> PairedController {
    device_pair_setup_with_noise(s, false).await
}

/// Like [`device_pair_setup`]. With `noise`, sends other frames before each reply.
async fn device_pair_setup_with_noise(s: DuplexStream, noise: bool) -> PairedController {
    pair_setup_steps(s, noise, PIN).await.0.expect("paired")
}

/// Fake device side of pair-setup that ends when the controller is paired
/// or the stream ends. Returns the paired controller, if any, and the number
/// of pair-setup frames read.
async fn device_pair_setup_count(s: DuplexStream) -> (Option<PairedController>, usize) {
    pair_setup_steps(s, false, PIN).await
}

/// Like [`device_pair_setup_count`], for a device that shows no PIN and
/// expects `password` as the secret.
async fn device_pair_setup_with_password(
    s: DuplexStream,
    password: &str,
) -> (Option<PairedController>, usize) {
    pair_setup_steps(s, false, password).await
}

/// Pair-setup with `secret` until the controller is paired or the stream
/// ends. With `noise`, sends other frames before each reply.
async fn pair_setup_steps(
    mut s: DuplexStream,
    noise: bool,
    secret: &str,
) -> (Option<PairedController>, usize) {
    let mut conn = Connection::new();
    let mut server = PairSetupServer::new(DEVICE_ID, &DEVICE_LTSK, secret, [9; 16], &[0x77; 32]);
    let mut frames = 0;
    while server.controller().is_none() {
        let Some(frame) = read_frame(&mut s, &mut conn).await else {
            break;
        };
        frames += 1;
        let tlv = pairing::decode(&frame.payload).unwrap();
        let reply = server.handle(&tlv).unwrap();
        if noise {
            send(&mut s, &mut conn, FrameType::NO_OP, &[]).await;
            send(&mut s, &mut conn, FrameType::U_OPACK, &[0xE0]).await;
        }
        send(
            &mut s,
            &mut conn,
            FrameType::PAIR_SETUP_NEXT,
            &pair_reply(&reply),
        )
        .await;
    }
    (server.controller().cloned(), frames)
}

/// A response. It has no `_i`, as a response of a real device.
fn response(xid: u32, content: impl FnOnce(&mut Encoder<'_>)) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(3, |e| {
        e.str("_x").int(xid.into());
        e.str("_t").int(MessageType::Response as i64);
        e.str("_c");
        content(e);
    });
    out
}

/// The answer of a real device to a request that has no handler.
fn no_handler_reply(xid: u32) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(6, |e| {
        e.str("_x").int(xid.into());
        e.str("_t").int(MessageType::Response as i64);
        e.str("_rT").int(0);
        e.str("_ec").int(58_822);
        e.str("_ed").str("RPErrorDomain");
        e.str("_c").dict(0, |_| {});
    });
    out
}

/// The answer of tvOS 27.3 to `_launchApp` with the bundle id of an app
/// that is not installed. It has no `_em`.
fn unknown_app_reply(xid: u32) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(6, |e| {
        e.str("_x").int(xid.into());
        e.str("_t").int(MessageType::Response as i64);
        e.str("_ec").int(4);
        e.str("_ed").str("FBSOpenApplicationServiceErrorDomain");
        e.str("_c").dict(0, |_| {});
        e.str("_eu").dict(2, |e| {
            e.str("_ec").int(4);
            e.str("_ed").str("FBSOpenApplicationErrorDomain");
        });
    });
    out
}

fn error_response(xid: u32, code: i64, message: &str) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(4, |e| {
        e.str("_x").int(xid.into());
        e.str("_t").int(3);
        e.str("_ec").int(code);
        e.str("_em").str(message);
    });
    out
}

/// Archived Siri capability as in `_siriInfo`: status 1 is on, 2 is off.
fn siri_capability(status: i64) -> Vec<u8> {
    use ratv_codec::bplist::Value as P;
    let dict = |entries: Vec<(&'static str, P<'static>)>| -> P<'static> {
        P::Dict(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    };
    dict(vec![
        ("$top", dict(vec![("root", P::Uid(1))])),
        (
            "$objects",
            P::Array(vec![
                P::String("$null".into()),
                dict(vec![("SVDAssistantEnabledCapabilityBacking", P::Uid(2))]),
                dict(vec![(
                    "primitivesMap_AssistantEnabledCapability::supportStatus",
                    P::Uid(3),
                )]),
                dict(vec![("supportStatus", P::Int(status))]),
            ]),
        ),
    ])
    .encode()
}

/// `SiriStatus` event: status 1 is on, 2 is off.
fn siri_status_event(status: i64) -> Vec<u8> {
    let capability = siri_capability(status);
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("SiriStatus");
        e.str("_x").int(4);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("deviceCapabilitiesV2").array(1, |e| {
                e.data(&capability);
            });
        });
    });
    ev
}

/// Answer to `FetchSiriStatus`, if any.
fn siri_fetch(log: &Watched<Log>, xid: u32) -> Option<Vec<u8>> {
    let (fetch, off) = {
        let mut log = log.lock().unwrap();
        log.siri_fetches += 1;
        (log.siri_fetch, log.siri_off)
    };
    let info = |e: &mut Encoder<'_>, status| {
        let capability = siri_capability(status);
        e.dict(1, |e| {
            e.str("deviceCapabilitiesV2").array(1, |e| {
                e.data(&capability);
            });
        });
    };
    match fetch {
        SiriFetch::Same => Some(response(xid, |e| info(e, if off { 2 } else { 1 }))),
        SiriFetch::On => Some(response(xid, |e| info(e, 1))),
        SiriFetch::Off => Some(response(xid, |e| {
            e.dict(1, |e| {
                e.str("_siriInfo");
                info(e, 2);
            });
        })),
        SiriFetch::Empty => Some(response(xid, |e| {
            e.dict(0, |_| {});
        })),
        SiriFetch::Error => Some(no_handler_reply(xid)),
        SiriFetch::Silent => None,
    }
}

/// `NowPlayingInfo` event with `archive` as its data.
fn now_playing_event_with(archive: &[u8]) -> Vec<u8> {
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("NowPlayingInfo");
        e.str("_x").int(5);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("NowPlayingInfoKey").data(archive);
        });
    });
    ev
}

/// `SupportedActions` event.
fn screen_event(guide: bool) -> Vec<u8> {
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("SupportedActions");
        e.str("_x").int(3);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("GuideSupportedKey").bool(guide);
        });
    });
    ev
}

/// `NowPlayingInfo` event whose archive root has no fields.
fn empty_now_playing_event() -> Vec<u8> {
    use ratv_codec::bplist::Value as P;
    let archive = P::Dict(
        [
            ("$top".into(), P::Dict([("root".into(), P::Uid(1))].into())),
            (
                "$objects".into(),
                P::Array(vec![P::String("$null".into()), P::Dict(Vec::new())]),
            ),
        ]
        .into(),
    )
    .encode();
    now_playing_event_with(&archive)
}

/// `NowPlayingInfo` event with a keyed archive, as the device sends it,
/// without `captionsEnabled`.
fn now_playing_event(title: &str, state: i64) -> Vec<u8> {
    now_playing_event_captions(title, state, None)
}

/// Like [`now_playing_event`], with `captions` as `captionsEnabled` in the root object. `None`
/// leaves the key out.
fn now_playing_event_captions(title: &str, state: i64, captions: Option<bool>) -> Vec<u8> {
    use ratv_codec::bplist::Value as P;
    let dict = |entries: Vec<(&'static str, P<'static>)>| -> P<'static> {
        P::Dict(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    };
    let mut root = vec![
        ("playbackState", P::Uid(2)),
        ("playbackRate", P::Uid(3)),
        ("metadata", P::Uid(4)),
        ("imageData", P::Uid(5)),
    ];
    if let Some(captions) = captions {
        root.push(("captionsEnabled", P::Bool(captions)));
    }
    let archive = dict(vec![
        ("$top", dict(vec![("root", P::Uid(1))])),
        (
            "$objects",
            P::Array(vec![
                P::String("$null".into()),
                dict(root),
                P::Int(state),
                P::Real(if state == 1 { 1.0 } else { 0.0 }),
                dict(vec![
                    ("title", P::Uid(6)),
                    ("timeOffset", P::Real(12.0)),
                    ("timestamp", P::Real(100.0)),
                ]),
                P::Data(b"jpeg".to_vec().into()),
                P::String(title.to_owned().into()),
            ]),
        ),
    ])
    .encode();
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("NowPlayingInfo");
        e.str("_x").int(5);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("NowPlayingInfoKey").data(&archive);
        });
    });
    ev
}

/// `SystemStatus` event with a power state, for example 1 for asleep.
fn system_status_event(state: i64) -> Vec<u8> {
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("SystemStatus");
        e.str("_x").int(6);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("state").int(state);
        });
    });
    ev
}

/// Test only request: the fake device sends a `SystemStatus` event with
/// this power state, then answers.
struct SendSystemStatus(i64);

impl ratv_companion::message::Outgoing for SendSystemStatus {
    const ID: &str = "sendSystemStatus";
    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("state").int(self.0);
        });
    }
}

/// Fails unless the fake recorded exactly these key events and media
/// commands, each media command in the status form, which the connection
/// to a fake device with the default options uses. Used by the `AppleTv`
/// tests, which need MRP.
#[cfg(feature = "mrp")]
fn assert_sent(log: &Watched<Log>, hid: &[(i64, i64)], media: &[i64]) {
    let log = log.lock().unwrap();
    assert_eq!((log.hid.as_slice(), log.media.as_slice()), (hid, media));
    let status = log.media_forms.iter().all(|f| *f == MediaForm::Status);
    assert!(status, "{:?}", log.media_forms);
}

fn empty(e: &mut Encoder<'_>) {
    e.dict(0, |_| {});
}

/// Fake device side of a session: pair-verify, then answers requests. Notes
/// each message of the client in [`Log::seen`], and sends
/// [`Log::device_requests`], [`Log::text_events`], [`Log::media_events`],
/// [`Log::captions_events`] and released held answers when the test asks for
/// them. Counts the close of the client in [`Log::closes`].
async fn device_session(
    mut s: impl DeviceIo,
    controller: PairedController,
    log: Arc<Watched<Log>>,
) {
    let mut conn = Connection::new();
    if !device_pair_verify(&mut s, &mut conn, controller).await {
        close_gracefully(s).await;
        return;
    }
    let connection = {
        let mut log = log.lock().unwrap();
        log.closes.started = true;
        log.seen.connections += 1;
        log.seen.connections
    };
    let mut session = Session {
        s,
        conn,
        log,
        connection,
        app_launched: false,
        text: TextState::default(),
        tv_remote: false,
        held_start: None,
        late_system_info: None,
        text_answered: false,
        connect_fetch: ConnectFetch::NotSeen,
        asked: Vec::new(),
        after_reply: None,
    };
    let device_closed = session.run().await;
    let Session { mut s, log, .. } = session;
    log.lock().unwrap().held.retain(|(c, ..)| *c != connection);
    if device_closed {
        close_gracefully(s).await;
        return;
    }
    log.lock().unwrap().client_closed = true;
    // `read_frame` gives `None` also after a read error. Then the probe fails.
    count_close(&mut s, true, &log).await;
}

/// What the fake device does with a request of the client: `Continue` with
/// the answer, or with `None` for no answer. `Break` when the device closes
/// the connection.
type Step = std::ops::ControlFlow<(), Option<Vec<u8>>>;

/// The integer field `key` of `msg`.
fn int_field(msg: &Message<'_>, key: &str) -> Option<i64> {
    msg.field(key).and_then(Value::as_i64)
}

/// State of one session of the fake device, after pair-verify.
struct Session<S> {
    s: S,
    conn: Connection,
    log: Arc<Watched<Log>>,
    /// Number of the session, counted from 1.
    connection: usize,
    /// A real device ends the session when another app is launched.
    app_launched: bool,
    /// Text input state of the session.
    text: TextState,
    /// tvOS 26 ignores `FetchAttentionState`, `FetchSiriStatus` and
    /// `FetchLaunchableApplicationsEvent` until a TV Remote session is started.
    tv_remote: bool,
    /// `_x` of a `_siriStart` that is answered when the Siri key up arrives.
    held_start: Option<u32>,
    /// `_x` of a `_systemInfo` whose error answer is sent after the `_tiStart` answer.
    late_system_info: Option<u32>,
    /// The device sent an answer to `_tiStart`.
    text_answered: bool,
    /// How the device answered the first `FetchMediaControlStatus`.
    connect_fetch: ConnectFetch,
    /// `_x` and `_i` of each request of the device that the client did not answer yet.
    asked: Vec<(i64, &'static str)>,
    /// Event of the current request that is sent after the reply.
    after_reply: Option<Vec<u8>>,
}

impl<S: DeviceIo> Session<S> {
    /// Answers the client until the session ends. Gives `true` when the
    /// device closed the connection, and `false` when the client did.
    async fn run(&mut self) -> bool {
        let connection = self.connection;
        loop {
            let delayed = self.text.next_delayed();
            let delayed_due = async {
                if let Some(at) = delayed {
                    tokio::time::sleep_until(at).await;
                }
            };
            let next = tokio::select! {
                frame = read_frame(&mut self.s, &mut self.conn) => Some(frame),
                // No limit: the fake waits for the client or for the test.
                () = self.log.until(|l| l.has_work(connection)) => None,
                () = delayed_due, if delayed.is_some() => None,
            };
            let Some(frame) = next else {
                self.send_work().await;
                continue;
            };
            let Some(frame) = frame else { return false };
            if self.request(&frame).await.is_break() {
                return true;
            }
        }
    }

    /// Sends `payload` as an OPACK frame.
    async fn send_opack(&mut self, payload: &[u8]) {
        send(&mut self.s, &mut self.conn, FrameType::E_OPACK, payload).await;
    }

    /// Sends what the test asked for or what is due: requests of the device,
    /// released and delayed answers, and events.
    async fn send_work(&mut self) {
        let (requests, mut answers) = take_work(&self.log, self.connection);
        for request in requests {
            let request = ask(&mut self.asked, request);
            self.send_opack(&request).await;
        }
        let delayed = self.text.take_delayed();
        answers.extend(delayed.into_iter().map(|answer| (Held::Text, answer)));
        for (which, answer) in answers {
            self.send_opack(&answer).await;
            if which == Held::Text {
                self.text_start_sent(&answer).await;
            }
            if which == Held::MediaFetch {
                after_media_fetch(&mut self.s, &mut self.conn, &self.log).await;
            }
        }
        let events = std::mem::take(&mut self.log.lock().unwrap().text_events);
        for TextEvent { id, payload } in events {
            let (log, text) = (&self.log, &mut self.text);
            send_text_event(&mut self.s, &mut self.conn, log, self.connection, text, id, &payload)
                .await;
        }
        let events = std::mem::take(&mut self.log.lock().unwrap().media_events);
        send_media_events(&mut self.s, &mut self.conn, &events).await;
        let (captions, state) = {
            let mut log = self.log.lock().unwrap();
            let state = if log.paused { 2 } else { 1 };
            (std::mem::take(&mut log.captions_events), state)
        };
        for captions in captions {
            let ev = now_playing_event_captions("Nocturne", state, Some(captions));
            self.send_opack(&ev).await;
        }
    }

    /// Notes a `_tiStart` answer that the device sent, and sends the late
    /// `_systemInfo` error answer after it.
    async fn text_start_sent(&mut self, answer: &[u8]) {
        self.text.sent(answer);
        self.text_answered = true;
        if let Some(xid) = self.late_system_info.take() {
            let error = no_handler_reply(xid);
            self.send_opack(&error).await;
        }
    }

    /// Handles one frame of the client. `Break` when the device closes the
    /// connection.
    async fn request(&mut self, frame: &ratv_companion::Frame) -> std::ops::ControlFlow<()> {
        assert_eq!(frame.ty, FrameType::E_OPACK);
        let msg = Message::decode(&frame.payload).unwrap();
        // A response has no `_i`. The only response of the client is the no-handler
        // answer to a request of the device.
        let id = msg.id().unwrap_or("").to_owned();
        assert!(
            id.is_empty() || msg.xid().is_some(),
            "no 32-bit _x in {msg:?}"
        );
        // The response is read by its raw `_x`, see `device_answer`.
        let xid = msg.xid().unwrap_or_default();
        record(&self.log, self.connection, &msg, &id);
        self.before_answer(&id).await;
        let reply = self.answer(&msg, &id, xid).await?;
        self.after_answer(&id, reply).await;
        std::ops::ControlFlow::Continue(())
    }

    /// Sends the events that the test set for the next request, and counts
    /// the request `id`.
    async fn before_answer(&mut self, id: &str) {
        let status = self.log.lock().unwrap().status_event.take();
        if let Some(state) = status {
            let ev = system_status_event(state);
            self.send_opack(&ev).await;
        }
        if std::mem::take(&mut self.log.lock().unwrap().siri_off_event) {
            let ev = siri_status_event(2);
            self.send_opack(&ev).await;
        }
        let invalid = self.log.lock().unwrap().invalid_payload.take();
        if let Some(text) = invalid {
            let mut payload = Vec::new();
            Encoder::new(&mut payload).str(&text);
            self.send_opack(&payload).await;
        }
        if id == "FetchCurrentNowPlayingInfoEvent" {
            self.log.lock().unwrap().now_playing_fetches += 1;
        }
        if id == "FetchAttentionState" {
            self.log.lock().unwrap().attention_fetches += 1;
        }
        if id == "_tiStop" {
            self.log.lock().unwrap().text_stops += 1;
            assert!(self.text.closing, "_tiStop before the close");
        }
        if id == "TVRCSessionStop" {
            self.text.closing = true;
        }
    }

    /// Sends the answer to the request `id`, if any, and what follows it.
    async fn after_answer(&mut self, id: &str, reply: Option<Vec<u8>>) {
        if let Some(reply) = reply {
            self.send_opack(&reply).await;
            if id == "_tiStart" {
                self.text_start_sent(&reply).await;
            }
            if id == "FetchMediaControlStatus" {
                after_media_fetch(&mut self.s, &mut self.conn, &self.log).await;
            }
        }
        if let Some(ev) = self.after_reply.take() {
            let idle = system_status_event(4);
            self.send_opack(&idle).await;
            // No limit: the fake waits until the test sets `send_paused`.
            self.log.until(|l| l.send_paused).await;
            self.send_opack(&ev).await;
        }
    }

    /// Handles the request `id` of the client and gives the answer.
    async fn answer(&mut self, msg: &Message<'_>, id: &str, xid: u32) -> Step {
        let reply = match id {
            "_interest" => interest(&self.log, msg, self.connect_fetch),
            "_systemInfo" => self.system_info_request(msg, xid),
            "_tiStop" | "_touchStop" | "TVRCSessionStop" => return self.stop(id, xid),
            "_touchStart" => self.touch_start(xid),
            "_hidT" => {
                self.touch(msg);
                None
            }
            "_sessionStart" => self.session_start(xid),
            "TVRCSessionStart" => self.tv_remote_start(msg, xid),
            "FetchAttentionState" | "FetchSiriStatus" if !self.tv_remote => None,
            "FetchSiriStatus" => siri_fetch(&self.log, xid),
            "_sessionStop" => self.session_stop(xid),
            "_hidC" => return self.key(msg, xid).await,
            "_mcc" => Some(self.legacy_media_command(msg, xid)),
            "MediaControlCommand" => self.media_command(msg, xid),
            "FetchMediaControlStatus" => self.media_status(xid).await,
            "FetchAttentionState" => self.attention(xid),
            "FetchSupportedActionsEvent" => {
                // The event comes before the response; `late_screen` tests the other order.
                if !self.log.lock().unwrap().late_screen {
                    self.send_opack(&screen_event(true)).await;
                }
                Some(response(xid, empty))
            }
            "FetchCurrentNowPlayingInfoEvent" => self.now_playing(xid).await,
            "FetchUserAccountsEvent" => {
                Some(user_accounts(&mut self.s, &mut self.conn, &self.log, xid).await)
            }
            "SwitchUserAccountEvent" => {
                let account = msg.field("SwitchAccountID").and_then(Value::as_str);
                self.log.lock().unwrap().account = account.map(str::to_owned);
                Some(response(xid, empty))
            }
            "FetchLaunchableApplicationsEvent" => app_fetch(&self.log, msg, xid, self.tv_remote),
            "LaunchApp" => self.launch_app(msg, xid).await,
            "ToggleCaptions" => self.toggle_captions(msg, xid),
            "_launchApp" => Some(self.launch(msg, xid)),
            "_tiStart" => self.text_start(xid),
            "_tiC" => {
                self.text_change(msg).await;
                None
            }
            "_siriStart" | "_siriStop" => self.siri(msg, id, xid),
            "_siA" => self.siri_packet(msg),
            "" => {
                self.device_answer(msg);
                None
            }
            // Test only: the device sends `_siriEndpoint` now, as a late one
            // from an earlier session would come.
            "sendSiriEndpoint" => {
                let ev = ask(&mut self.asked, SIRI_ENDPOINT);
                self.send_opack(&ev).await;
                Some(response(xid, empty))
            }
            // Test only: the device sends `SystemStatus` with the power state
            // in `state`.
            "sendSystemStatus" => {
                let ev = system_status_event(int_field(msg, "state").unwrap());
                self.send_opack(&ev).await;
                Some(response(xid, empty))
            }
            // Test only: the device sends `SiriStatus` with Siri off.
            "turnSiriOff" => {
                let ev = siri_status_event(2);
                self.send_opack(&ev).await;
                Some(response(xid, empty))
            }
            // Test only: the device sends `MediaControlStatus` and `_iMC` with
            // flags 0, as tvOS 27 does when a player closes.
            "closePlayer" => {
                close_player(&mut self.s, &mut self.conn).await;
                Some(response(xid, empty))
            }
            "silent" | "filler" => None,
            _ => panic!("unexpected request {id}"),
        };
        Step::Continue(reply)
    }

    /// `_systemInfo`.
    fn system_info_request(&mut self, msg: &Message<'_>, xid: u32) -> Option<Vec<u8>> {
        if !self.log.lock().unwrap().fail_system_info {
            return Some(system_info(&self.log, msg, xid));
        }
        if self.log.lock().unwrap().late_system_info_error && !self.text_answered {
            self.late_system_info = Some(xid);
            None
        } else {
            Some(no_handler_reply(xid))
        }
    }

    /// `_tiStop`, `_touchStop` and `TVRCSessionStop`.
    fn stop(&self, id: &str, xid: u32) -> Step {
        let log = self.log.lock().unwrap();
        // No answer: the device closes the connection.
        if id == "TVRCSessionStop" && log.close_on_tv_remote_stop {
            return Step::Break(());
        }
        Step::Continue((!log.silent_close).then(|| response(xid, empty)))
    }

    /// `_touchStart`.
    fn touch_start(&self, xid: u32) -> Option<Vec<u8>> {
        let answer = self.log.lock().unwrap().touch_start;
        match answer {
            TouchStartAnswer::Id => Some(touch_start_reply(xid)),
            TouchStartAnswer::NoId => Some(response(xid, empty)),
            TouchStartAnswer::Silent => None,
            TouchStartAnswer::Held => {
                hold(&self.log, self.connection, Held::Touch, touch_start_reply(xid))
            }
        }
    }

    /// `_hidT`: notes the touch. It has no answer.
    fn touch(&self, msg: &Message<'_>) {
        let int = |key| int_field(msg, key).unwrap();
        let touch = (int("_cx"), int("_cy"), int("_tPh"));
        let time = int("_ns");
        let mut log = self.log.lock().unwrap();
        log.touches.push(touch);
        log.touch_times.push(time);
    }

    /// `_sessionStart`.
    fn session_start(&self, xid: u32) -> Option<Vec<u8>> {
        let with_id = response(xid, |e| {
            e.dict(1, |e| {
                e.str("_sid").int(77);
            });
        });
        let answer = self.log.lock().unwrap().session_start;
        match answer {
            SessionStartAnswer::Id => Some(with_id),
            SessionStartAnswer::NoId => Some(response(xid, empty)),
            SessionStartAnswer::Held => hold(&self.log, self.connection, Held::Session, with_id),
            SessionStartAnswer::Error => Some(no_handler_reply(xid)),
        }
    }

    /// `TVRCSessionStart`.
    fn tv_remote_start(&mut self, msg: &Message<'_>, xid: u32) -> Option<Vec<u8>> {
        assert_eq!(
            msg.field("ProtocolVersionKey").and_then(Value::as_str),
            Some("1.2")
        );
        // Also without an answer: the device read the request.
        self.tv_remote = true;
        let answer = self.log.lock().unwrap().tv_remote_start;
        match answer {
            Answer::Accept => Some(response(xid, empty)),
            Answer::Refuse => Some(no_handler_reply(xid)),
            Answer::Silent => None,
            Answer::Held => {
                hold(&self.log, self.connection, Held::TvRemote, response(xid, empty))
            }
        }
    }

    /// `_sessionStop`.
    fn session_stop(&self, xid: u32) -> Option<Vec<u8>> {
        let mut log = self.log.lock().unwrap();
        if log.silent_close {
            log.session_stopped = true;
            return None;
        }
        if self.app_launched {
            return Some(error_response(xid, 58809, "Session not found"));
        }
        log.session_stopped = true;
        (!log.no_stop_reply).then(|| response(xid, empty))
    }

    /// `_hidC`.
    async fn key(&mut self, msg: &Message<'_>, xid: u32) -> Step {
        let int = |key| int_field(msg, key);
        // The Siri key up.
        if (int("_hidC"), int("_hBtS")) == (Some(10), Some(2))
            && let Some(start) = self.held_start.take()
        {
            let refused = error_response(start, -6705, "Siri failed");
            self.send_opack(&refused).await;
        }
        let after_reply = &mut self.after_reply;
        let reply =
            hid_command(&mut self.s, &mut self.conn, &self.log, msg, xid, after_reply).await;
        let key = (int("_hidC").unwrap(), int("_hBtS").unwrap());
        let (close, held) = {
            let log = self.log.lock().unwrap();
            (log.close_keys.contains(&key), log.held_keys.contains(&key))
        };
        // No answer: the device closes the connection.
        if close {
            return Step::Break(());
        }
        Step::Continue(match reply {
            Some(reply) if held => {
                hold(&self.log, self.connection, Held::Key(key.0, key.1), reply)
            }
            reply => reply,
        })
    }

    /// `_mcc`.
    fn legacy_media_command(&self, msg: &Message<'_>, xid: u32) -> Vec<u8> {
        let checked = !self.log.lock().unwrap().no_media_command_checks;
        assert!(
            !checked || self.connect_fetch != ConnectFetch::InTime,
            "_mcc after an answered FetchMediaControlStatus"
        );
        media_control(&self.log, msg, xid, MediaForm::Legacy)
    }

    /// `MediaControlCommand`.
    fn media_command(&self, msg: &Message<'_>, xid: u32) -> Option<Vec<u8>> {
        let (checked, answer) = {
            let log = self.log.lock().unwrap();
            let checked = !log.no_media_command_checks;
            (checked, log.media_command)
        };
        assert!(
            !checked || self.connect_fetch == ConnectFetch::InTime,
            "MediaControlCommand without an answered FetchMediaControlStatus"
        );
        let reply = media_control(&self.log, msg, xid, MediaForm::Status);
        match answer {
            MediaCommandAnswer::Accept => Some(reply),
            MediaCommandAnswer::Error => Some(error_response(xid, -6705, "Media command failed")),
            MediaCommandAnswer::Silent => None,
        }
    }

    /// `FetchMediaControlStatus`.
    async fn media_status(&mut self, xid: u32) -> Option<Vec<u8>> {
        let (fetch, answer) = media_fetch(&self.log, xid);
        if self.connect_fetch == ConnectFetch::NotSeen {
            self.connect_fetch = match fetch {
                MediaFetch::Flags | MediaFetch::NoFlags => ConnectFetch::InTime,
                _ => ConnectFetch::NotInTime,
            };
        }
        if answer.is_some() {
            let events = std::mem::take(&mut self.log.lock().unwrap().media_events_before_fetch);
            send_media_events(&mut self.s, &mut self.conn, &events).await;
        }
        match answer {
            Some(answer) if fetch == MediaFetch::Late => {
                hold(&self.log, self.connection, Held::MediaFetch, answer)
            }
            answer => answer,
        }
    }

    /// `FetchAttentionState` in a TV Remote session.
    fn attention(&self, xid: u32) -> Option<Vec<u8>> {
        let state = {
            let mut log = self.log.lock().unwrap();
            if log.no_attention {
                return None;
            }
            if std::mem::take(&mut log.fail_attention) {
                return Some(no_handler_reply(xid));
            }
            log.attention_once.take().or(log.attention).unwrap_or(3)
        };
        Some(response(xid, |e| {
            e.dict(1, |e| {
                e.str("state").int(state);
            });
        }))
    }

    /// `FetchCurrentNowPlayingInfoEvent`.
    async fn now_playing(&mut self, xid: u32) -> Option<Vec<u8>> {
        let ev = {
            let log = self.log.lock().unwrap();
            if log.no_now_playing {
                return None;
            }
            if log.fail_now_playing {
                return Some(no_handler_reply(xid));
            }
            if log.silent_now_playing {
                return Some(response(xid, empty));
            }
            if log.late_now_playing {
                now_playing_event_with(b"not a plist")
            } else {
                let state = if log.paused { 2 } else { 1 };
                now_playing_event_captions("Nocturne", state, log.now_playing_captions)
            }
        };
        self.send_opack(&ev).await;
        Some(response(xid, empty))
    }

    /// `LaunchApp`.
    async fn launch_app(&mut self, msg: &Message<'_>, xid: u32) -> Option<Vec<u8>> {
        let bundle = msg.field("BundleIDKey").and_then(Value::as_str);
        let bundle = bundle.expect("BundleIDKey as text").to_owned();
        let (answer, held) = {
            let mut log = self.log.lock().unwrap();
            log.launches.push(("LaunchApp", bundle));
            (log.launch_app, log.hold_launch_app)
        };
        if held {
            // No limit: the fake waits until the test sets `send_launch_app`.
            self.log.until(|l| l.send_launch_app).await;
        }
        match answer {
            LaunchAppAnswer::Accept => {
                self.app_launched = true;
                Some(response(xid, empty))
            }
            LaunchAppAnswer::Refuse => Some(no_handler_reply(xid)),
            LaunchAppAnswer::Error => Some(error_response(xid, -6727, "Launch failed")),
            LaunchAppAnswer::Silent => None,
        }
    }

    /// `ToggleCaptions`.
    fn toggle_captions(&self, msg: &Message<'_>, xid: u32) -> Option<Vec<u8>> {
        let content = msg.content().map_or(Value::Null, |v| v.clone().into_owned());
        let answer = {
            let mut log = self.log.lock().unwrap();
            log.toggle_captions.push(content);
            log.toggle_captions_answer
        };
        match answer {
            CaptionsAnswer::Accept => Some(response(xid, empty)),
            CaptionsAnswer::Error => Some(no_handler_reply(xid)),
            CaptionsAnswer::Silent => None,
        }
    }

    /// `_launchApp`.
    fn launch(&mut self, msg: &Message<'_>, xid: u32) -> Vec<u8> {
        let bundle = msg
            .field("_bundleID")
            .or_else(|| msg.field("_urlS"))
            .and_then(Value::as_str)
            .unwrap()
            .to_owned();
        let missing = bundle == "missing";
        self.log.lock().unwrap().launches.push(("_launchApp", bundle));
        if missing {
            unknown_app_reply(xid)
        } else {
            self.app_launched = true;
            response(xid, empty)
        }
    }

    /// `_tiStart`.
    fn text_start(&mut self, xid: u32) -> Option<Vec<u8>> {
        self.text.starts += 1;
        let starts = self.text.starts;
        let (planned, answer) = {
            let mut log = self.log.lock().unwrap();
            log.text_starts += 1;
            let mut planned = log.text_start_answers.iter();
            let planned = planned
                .find(|(number, _)| *number == starts)
                .map(|(_, answer)| answer.clone());
            (planned, log.text_start)
        };
        assert!(!self.text.started, "_tiStart after an answered one");
        let (answer, payload, delay, late) = match planned {
            None => (answer, None, Duration::ZERO, false),
            Some(TextStart::Payload(payload)) => {
                (Answer::Accept, Some(payload), Duration::ZERO, false)
            }
            Some(TextStart::Error) => (Answer::Refuse, None, Duration::ZERO, false),
            Some(TextStart::Delayed { payload, delay, late }) => {
                (Answer::Accept, Some(payload), delay, late)
            }
            Some(TextStart::Held { payload, late }) => {
                (Answer::Held, Some(payload), Duration::ZERO, late)
            }
            Some(TextStart::Silent) => (Answer::Silent, None, Duration::ZERO, false),
        };
        match answer {
            Answer::Refuse => Some(no_handler_reply(xid)),
            Answer::Silent => None,
            Answer::Accept | Answer::Held => {
                let reply = payload.map_or_else(
                    || text_start_reply(&self.log, xid),
                    |payload| response(xid, |e| payload.content(e)),
                );
                if !late {
                    self.text.in_time.push(xid);
                }
                if answer == Answer::Held {
                    hold(&self.log, self.connection, Held::Text, reply)
                } else if delay.is_zero() {
                    Some(reply)
                } else {
                    let at = tokio::time::Instant::now() + delay;
                    self.text.delayed.push((at, reply));
                    None
                }
            }
        }
    }

    /// `_tiC`: applies the text operation. It has no answer.
    async fn text_change(&mut self, msg: &Message<'_>) {
        assert_eq!(int_field(msg, "_tiV"), Some(1));
        let data = msg.field("_tiD").and_then(Value::as_bytes).unwrap();
        apply_text_operation(data, self.text.uuid, &self.log);
        let echo = {
            let log = self.log.lock().unwrap();
            log.echo_text_changes.then(|| DevicePayload {
                uuid: self.text.uuid.map(Vec::from),
                ..DevicePayload::of(&log.text_field)
            })
        };
        if let Some(echo) = echo {
            let (log, text) = (&self.log, &mut self.text);
            send_text_event(&mut self.s, &mut self.conn, log, self.connection, text, "_tiC", &echo)
                .await;
        }
    }

    /// `_siriStart` and `_siriStop`.
    fn siri(&mut self, msg: &Message<'_>, id: &str, xid: u32) -> Option<Vec<u8>> {
        // Floats, not integers.
        for key in ["_vtDurMs", "_vtTwoShotSec"] {
            assert_eq!(msg.field(key), Some(&Value::Float(0.0)), "{key}");
        }
        assert_eq!(msg.value().get("_isVT"), None);
        // A boolean, not an integer.
        let ptt = msg.value().get("_pttEligible").map(|v| {
            v.as_bool()
                .unwrap_or_else(|| panic!("_pttEligible is {v:?}"))
        });
        let mut log = self.log.lock().unwrap();
        log.siri.push(id.trim_start_matches("_siri").to_lowercase());
        log.siri_ptt.push(ptt);
        let answer = if id == "_siriStart" {
            log.siri_start
        } else if log.siri_stop_error {
            SiriStartAnswer::Refuse
        } else {
            SiriStartAnswer::Accept
        };
        match answer {
            SiriStartAnswer::Accept => Some(response(xid, empty)),
            SiriStartAnswer::Refuse => Some(error_response(xid, -6705, "Siri failed")),
            SiriStartAnswer::Silent => None,
            SiriStartAnswer::RefuseAtKeyUp => {
                self.held_start = Some(xid);
                None
            }
        }
    }

    /// `_siA`: gives the `_siriEndpoint` request of the device at the end of
    /// speech.
    fn siri_packet(&mut self, msg: &Message<'_>) -> Option<Vec<u8>> {
        let (audio, level) = siri_audio(msg);
        // A packet of 99 bytes stands for the end of speech.
        let end = audio.starts_with("99");
        let mut log = self.log.lock().unwrap();
        log.siri.push(audio);
        log.siri_levels.push(level);
        end.then(|| ask(&mut self.asked, SIRI_ENDPOINT))
    }

    /// The answer to a request of the device: the error answer of a request
    /// that has no handler.
    fn device_answer(&mut self, msg: &Message<'_>) {
        assert_eq!(msg.kind(), Some(MessageType::Response));
        assert_eq!(msg.value().get("_i"), None);
        let header = |key: &str| msg.value().get(key);
        assert_eq!(header("_rT"), Some(&Value::Int(0)));
        assert_eq!(header("_ec"), Some(&Value::Int(58_822)));
        assert_eq!(
            header("_ed").and_then(Value::as_str),
            Some("RPErrorDomain")
        );
        assert_eq!(header("_em"), None);
        assert_eq!(header("_btHP"), None);
        let content = msg.content().and_then(Value::as_dict);
        assert_eq!(content.map(<[_]>::len), Some(0));
        let raw = header("_x").and_then(Value::as_i64);
        let request = self
            .asked
            .iter()
            .position(|(x, _)| Some(*x) == raw)
            .map(|i| self.asked.remove(i).1);
        assert!(request.is_some(), "answer to no request of the device: {msg:?}");
        let mut log = self.log.lock().unwrap();
        log.seen.no_handler_replies.push(raw.unwrap());
        if request == Some(SIRI_ENDPOINT.id) {
            log.siri.push("endpoint reply".into());
        }
    }
}

/// Adds a message of the client to [`Log::seen`].
fn record(log: &Watched<Log>, connection: usize, msg: &Message<'_>, id: &str) {
    let owned = |v: Option<&Value<'_>>| v.map(|v| v.clone().into_owned());
    let names = |key: &str| -> Option<Vec<String>> {
        let names = msg.field(key)?.as_array().expect("an array of names");
        let name = |v: &Value<'_>| v.as_str().expect("a name").to_owned();
        Some(names.iter().map(name).collect())
    };
    let interest = id == "_interest";
    let received = Received {
        connection,
        id: id.to_owned(),
        kind: msg.kind(),
        xid: msg.value().get("_x").and_then(Value::as_i64),
        bt_hp: owned(msg.value().get("_btHP")),
        register: if interest { names("_regEvents") } else { None },
        deregister: if interest { names("_deregEvents") } else { None },
    };
    let content = || owned(msg.content()).unwrap_or(Value::Null);
    let mut log = log.lock().unwrap();
    let seen = &mut log.seen;
    seen.messages.push(received);
    match id {
        "_systemInfo" => seen.system_infos.push(content()),
        "_sessionStart" => seen.session_starts.push(content()),
        "_sessionStop" => seen.session_stops.push(content()),
        "_touchStop" => seen.touch_stops.push(owned(msg.field("_i"))),
        _ => {}
    }
}

/// Holds `answer` until the test releases it, see [`Log::release`].
fn hold(log: &Watched<Log>, connection: usize, which: Held, answer: Vec<u8>) -> Option<Vec<u8>> {
    log.lock().unwrap().held.push((connection, which, answer));
    None
}

/// Takes the requests that the device sends on its own, and the held
/// answers of the session `connection` that the test released, in the order
/// of the releases. A release takes the first held answer of its kind;
/// [`Held::MediaFetch`] takes all of them.
fn take_work(log: &Watched<Log>, connection: usize) -> (Vec<DeviceRequest>, Vec<(Held, Vec<u8>)>) {
    let mut log = log.lock().unwrap();
    let log = &mut *log;
    let requests = std::mem::take(&mut log.device_requests);
    let mut answers = Vec::new();
    let held = &mut log.held;
    log.released.retain(|which| {
        let mut waits = true;
        while let Some(i) = held
            .iter()
            .position(|(c, h, _)| *c == connection && h == which)
        {
            let (_, which, answer) = held.remove(i);
            answers.push((which, answer));
            waits = false;
            if which != Held::MediaFetch {
                break;
            }
        }
        waits
    });
    (requests, answers)
}

/// Encodes `request` and notes its `_x` in `asked`, if it has one.
fn ask(asked: &mut Vec<(i64, &'static str)>, request: DeviceRequest) -> Vec<u8> {
    if let Some(xid) = request.xid {
        asked.push((xid, request.id));
    }
    request.encode()
}

/// Answer to `_touchStart`, with the touch id in the content.
fn touch_start_reply(xid: u32) -> Vec<u8> {
    response(xid, |e| {
        e.dict(1, |e| {
            e.str("_i").int(TOUCH_ID);
        });
    })
}

/// Answer to `_tiStart` from a device that knows the request: without a
/// `_tiD` with [`Log::no_text_field`], else with [`Log::text_data`] as the
/// `_tiD`, else the payload of [`Log::text_field`] with every part.
fn text_start_reply(log: &Watched<Log>, xid: u32) -> Vec<u8> {
    let (no_field, data, field) = {
        let log = log.lock().unwrap();
        let field = DevicePayload::of(&log.text_field);
        (log.no_text_field, log.text_data.clone(), field)
    };
    if no_field {
        return response(xid, empty);
    }
    let Some(archive) = data else {
        return response(xid, |e| field.content(e));
    };
    response(xid, |e| {
        e.dict(1, |e| {
            e.str("_tiD").data(&archive);
        });
    })
}

/// Sends the text event `id` with `payload` on the session `connection`, if
/// the session registered `id` and has not removed it. Notes a sent event in
/// [`Log::sent_text_events`].
async fn send_text_event(
    s: &mut impl DeviceIo,
    conn: &mut Connection,
    log: &Watched<Log>,
    connection: usize,
    text: &mut TextState,
    id: &'static str,
    payload: &DevicePayload,
) {
    assert!(TEXT_EVENTS.contains(&id), "no text event: {id}");
    if !log.lock().unwrap().seen.registered(connection, id) {
        return;
    }
    let event = text_event(id, payload);
    send(s, conn, FrameType::E_OPACK, &event).await;
    text.sent(&event);
    log.lock().unwrap().sent_text_events.push(id);
}

/// Checks an `_interest` event in the form of the iPhone remote: one name
/// from [`REGISTERED_EVENTS`] in `_regEvents` or in `_deregEvents`, not
/// both. The name can be `_iMC` only when `connect_fetch` is
/// [`ConnectFetch::NotInTime`]. Returns the `_iMC` event that answers it
/// when it registers `_iMC`.
fn interest(log: &Watched<Log>, msg: &Message<'_>, connect_fetch: ConnectFetch) -> Option<Vec<u8>> {
    let names = |key: &str| msg.field(key).map(|v| v.as_array().unwrap());
    let (reg, dereg) = (names("_regEvents"), names("_deregEvents"));
    let has = |name: &str| reg.is_some_and(|r| r.iter().any(|v| v.as_str() == Some(name)));
    let flags = {
        let mut log = log.lock().unwrap();
        log.interests += 1;
        log.media_flags.unwrap_or(0x103)
    };
    assert!(reg.is_none() || dereg.is_none(), "{msg:?}");
    let all: Vec<_> = reg.into_iter().chain(dereg).flatten().collect();
    let [name] = all.as_slice() else {
        panic!("not one name in {msg:?}");
    };
    let name = name.as_str();
    assert!(name.is_some_and(|n| REGISTERED_EVENTS.contains(&n)), "{msg:?}");
    assert!(
        name != Some("_iMC") || connect_fetch == ConnectFetch::NotInTime,
        "_iMC without a failed FetchMediaControlStatus: {msg:?}"
    );
    if !has("_iMC") {
        return None;
    }
    let mut ev = Vec::new();
    Encoder::new(&mut ev).dict(4, |e| {
        e.str("_i").str("_iMC");
        e.str("_x").int(1);
        e.str("_t").int(MessageType::Event as i64);
        e.str("_c").dict(1, |e| {
            e.str("_mcF").int(flags);
        });
    });
    Some(ev)
}

/// Checks a `FetchLaunchableApplicationsEvent` request and notes it in
/// [`Log::app_requests`]. Returns the answer, if it has one: none before
/// `TVRCSessionStart` (`tv_remote` is false), the answer of bundle id to
/// name for a request with empty content, else by [`Log::app_fetch`].
///
/// Fails the test when a request with content does not have
/// `IncludeAppMetadataKey` and `UsePNG` as true, and
/// `AppRangeStartingIndexKey` and `AppRangeCountKey` as text of decimal
/// digits.
fn app_fetch(log: &Watched<Log>, msg: &Message<'_>, xid: u32, tv_remote: bool) -> Option<Vec<u8>> {
    let content = msg.content().and_then(Value::as_dict);
    let request = if content.expect("a content dictionary").is_empty() {
        AppRequest::EmptyContent
    } else {
        for key in ["IncludeAppMetadataKey", "UsePNG"] {
            let flag = msg.field(key).and_then(Value::as_bool);
            assert_eq!(flag, Some(true), "{key} is not true");
        }
        let digits = |key: &str| {
            let text = msg.field(key).and_then(Value::as_str);
            let text = text.unwrap_or_else(|| panic!("{key} is not text"));
            assert!(
                !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()),
                "{key} {text:?} is not text of decimal digits"
            );
            text.to_owned()
        };
        AppRequest::Range {
            start: digits("AppRangeStartingIndexKey"),
            count: digits("AppRangeCountKey"),
        }
    };
    // A number that does not fit is past the end of every list.
    let number = |text: &str| text.parse().unwrap_or(usize::MAX);
    let range = match &request {
        AppRequest::EmptyContent => None,
        AppRequest::Range { start, count } => Some((number(start), number(count))),
    };
    let mut log = log.lock().unwrap();
    log.app_requests.push(request);
    if !tv_remote {
        return None;
    }
    let names = |xid| {
        response(xid, |e| {
            e.dict(1, |e| {
                e.str("com.netflix.Netflix").str("Netflix");
            });
        })
    };
    let Some((start, count)) = range else {
        return Some(names(xid));
    };
    let default;
    let apps = if let Some(apps) = &log.apps {
        apps.as_slice()
    } else {
        default = default_apps();
        &default
    };
    match log.app_fetch {
        AppFetch::List => {
            let start = start.min(apps.len());
            let end = start.saturating_add(count).min(apps.len());
            Some(app_infos(xid, &apps[start..end], apps.len()))
        }
        AppFetch::Names => Some(names(xid)),
        AppFetch::TwoEntries => Some(app_infos(xid, &apps[..2], apps.len())),
        AppFetch::Error => Some(error_response(xid, -6705, "Fetch failed")),
        AppFetch::Silent => None,
    }
}

/// Answer to `FetchLaunchableApplicationsEvent` with content: `AppInfos`
/// with one entry for each app of `apps`, and `AppCountKey` with `total`.
fn app_infos(xid: u32, apps: &[DeviceApp], total: usize) -> Vec<u8> {
    response(xid, |e| {
        e.dict(2, |e| {
            e.str("AppInfos").dict(apps.len(), |e| {
                for app in apps {
                    let len = 1
                        + usize::from(app.image.is_some())
                        + usize::from(app.app_type.is_some())
                        + usize::from(app.genre.is_some());
                    e.str(&app.bundle_id).dict(len, |e| {
                        e.str("LocalizedAppName").str(&app.name);
                        if let Some(image) = &app.image {
                            e.str("ImageKey").data(image);
                        }
                        if let Some(app_type) = app.app_type {
                            e.str("ApplicationTypeKey").int(app_type);
                        }
                        if let Some(genre) = app.genre {
                            e.str("ApplicationGenreKey").int(genre);
                        }
                    });
                }
            });
            e.str("AppCountKey").int(i64::try_from(total).unwrap());
        });
    })
}

/// Notes a `FetchMediaControlStatus` request, the last message read, in
/// [`Seen::media_fetches`]. Returns how the device answers it and the
/// answer, if it has one: [`MediaFetch::Silent`] and no answer while
/// [`Log::silent_media_fetches`] is not 0, else by [`Log::media_fetch`]. The
/// caller holds the answer of [`MediaFetch::Late`].
fn media_fetch(log: &Watched<Log>, xid: u32) -> (MediaFetch, Option<Vec<u8>>) {
    let mut log = log.lock().unwrap();
    let place = log.seen.messages.len() - 1;
    log.seen.media_fetches.push(place);
    if log.silent_media_fetches > 0 {
        log.silent_media_fetches -= 1;
        return (MediaFetch::Silent, None);
    }
    let flags = log.media_flags.unwrap_or(0x103);
    let fetch = log.media_fetch;
    drop(log);
    let answer = match fetch {
        MediaFetch::Flags | MediaFetch::Late => Some(response(xid, |e| {
            e.dict(1, |e| {
                e.str("MediaControlFlags").int(flags);
            });
        })),
        MediaFetch::NoFlags => Some(response(xid, empty)),
        MediaFetch::Refuse => Some(no_handler_reply(xid)),
        MediaFetch::Error => Some(error_response(xid, -6705, "Fetch failed")),
        MediaFetch::Silent => None,
    };
    (fetch, answer)
}

/// Sends each of `events`: `MediaControlStatus` with `MediaControlFlags`, or
/// `_iMC` with `_mcF`, without the key when the event has no flags.
async fn send_media_events(s: &mut impl DeviceIo, conn: &mut Connection, events: &[MediaEvent]) {
    for event in events {
        let (id, key) = match event.form {
            MediaForm::Status => ("MediaControlStatus", "MediaControlFlags"),
            MediaForm::Legacy => ("_iMC", "_mcF"),
        };
        let mut ev = Vec::new();
        Encoder::new(&mut ev).dict(4, |e| {
            e.str("_i").str(id);
            e.str("_x").int(5);
            e.str("_t").int(MessageType::Event as i64);
            e.str("_c").dict(usize::from(event.flags.is_some()), |e| {
                if let Some(flags) = event.flags {
                    e.str(key).int(flags);
                }
            });
        });
        send(s, conn, FrameType::E_OPACK, &ev).await;
    }
}

/// Called after the device sent an answer to `FetchMediaControlStatus`:
/// sends [`Log::media_events_after_fetch`], then releases the held answer of
/// [`Log::release_after_media_fetch`].
async fn after_media_fetch(s: &mut impl DeviceIo, conn: &mut Connection, log: &Watched<Log>) {
    let events = std::mem::take(&mut log.lock().unwrap().media_events_after_fetch);
    send_media_events(s, conn, &events).await;
    let mut log = log.lock().unwrap();
    if let Some(which) = log.release_after_media_fetch.take() {
        log.release(which);
    }
}

/// Sends `MediaControlStatus` and `_iMC` with flags 0.
async fn close_player(s: &mut impl DeviceIo, conn: &mut Connection) {
    for (event, key) in [
        ("MediaControlStatus", "MediaControlFlags"),
        ("_iMC", "_mcF"),
    ] {
        let mut ev = Vec::new();
        Encoder::new(&mut ev).dict(4, |e| {
            e.str("_i").str(event);
            e.str("_x").int(5);
            e.str("_t").int(MessageType::Event as i64);
            e.str("_c").dict(1, |e| {
                e.str(key).int(0);
            });
        });
        send(s, conn, FrameType::E_OPACK, &ev).await;
    }
}

/// Fake device side of pair-verify. Enables encryption on `conn` and returns
/// true when verification succeeds.
async fn device_pair_verify(
    s: &mut impl DeviceIo,
    conn: &mut Connection,
    controller: PairedController,
) -> bool {
    let mut server = PairVerifyServer::new(
        DEVICE_ID,
        &DEVICE_LTSK,
        &controller.id,
        controller.ltpk,
        [0x55; 32],
    );
    while server.shared_secret().is_none() {
        let Some(frame) = read_frame(s, conn).await else {
            return false;
        };
        let tlv = pairing::decode(&frame.payload).unwrap();
        let reply = server.handle(&tlv).unwrap();
        send(s, conn, FrameType::PAIR_VERIFY_NEXT, &pair_reply(&reply)).await;
        // Tag 7 is the HAP error item: verification failed.
        let tlv = ratv_codec::tlv8::Tlv8::decode(&reply).unwrap();
        if tlv.get(0x07).is_some() {
            return false;
        }
    }
    conn.enable_device_encryption(server.shared_secret().unwrap());
    true
}

/// Answer to `_systemInfo`, with [`Log::source_version`] as `_sv` if set. Logs the IDs of the
/// client.
fn system_info(log: &Watched<Log>, msg: &Message<'_>, xid: u32) -> Vec<u8> {
    let text = |k: &str| msg.field(k).and_then(Value::as_str).unwrap().to_owned();
    log.lock().unwrap().system_ids = Some((text("_i"), text("_pubID")));
    let (status, version) = {
        let log = log.lock().unwrap();
        (if log.siri_off { 2 } else { 1 }, log.source_version.clone())
    };
    let capability = siri_capability(status);
    response(xid, |e| {
        e.dict(1 + usize::from(version.is_some()), |e| {
            if let Some(version) = &version {
                e.str("_sv").value(version);
            }
            e.str("_siriInfo").dict(1, |e| {
                e.str("deviceCapabilitiesV2").array(1, |e| {
                    e.data(&capability);
                });
            });
        });
    })
}

/// Handles a `_hidC` key event and returns the answer, if any. Logs the key,
/// a Siri key, a Menu press and a Menu click also with the Siri messages, and
/// can send a `SystemStatus` event first. Sets `after_reply` to the event to
/// send after the answer. The caller handles [`Log::held_keys`] and
/// [`Log::close_keys`].
async fn hid_command(
    s: &mut impl DeviceIo,
    conn: &mut Connection,
    log: &Watched<Log>,
    msg: &Message<'_>,
    xid: u32,
    after_reply: &mut Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let int = |k: &str| msg.field(k).and_then(Value::as_i64);
    let command = int("_hidC").unwrap();
    let state = int("_hBtS").unwrap();
    let key = (command, state);
    let (key_silent, key_error) = {
        let log = log.lock().unwrap();
        (log.silent_keys.contains(&key), log.error_keys.contains(&key))
    };
    let (menu_event, menu_error, menu_paused, hold_menu, siri_key_error, siri_key_silent) = {
        let mut log = log.lock().unwrap();
        log.hid.push((command, state));
        if command == 10 {
            let key = match state {
                0 => "click",
                1 => "down",
                2 => "up",
                _ => panic!("Siri key with _hBtS {state}"),
            };
            log.siri.push(key.into());
        }
        if (command, state) == (5, 1) {
            log.siri.push("menu".into());
        }
        if (command, state) == (5, 0) {
            log.siri.push("menu click".into());
        }
        (
            log.menu_event,
            log.menu_error,
            log.menu_paused,
            log.hold_menu,
            log.siri_key_error,
            log.siri_key_silent,
        )
    };
    if key_silent {
        return None;
    }
    if key_error {
        return Some(error_response(xid, -6700 - state, "Key failed"));
    }
    if command == 10 && siri_key_silent && state != 2 {
        return None;
    }
    if command == 10 && siri_key_error == Some(state) {
        return Some(error_response(xid, -6705, "Siri key failed"));
    }
    let menu_down = command == 5 && int("_hBtS") == Some(1);
    let menu_up = command == 5 && int("_hBtS") == Some(2);
    if menu_down && let Some(state) = menu_event {
        let ev = system_status_event(state);
        send(s, conn, FrameType::E_OPACK, &ev).await;
    }
    if menu_up && menu_paused {
        *after_reply = Some(now_playing_event("Song", 2));
    }
    if command == 5 && hold_menu {
        None
    } else if command == 5 && menu_error {
        Some(error_response(xid, -6705, "Menu failed"))
    } else {
        // Like a real device, no reply when the screensaver starts.
        (command != 11).then(|| response(xid, empty))
    }
}

/// Answer to a media command in `form`: `_mcc` with `_skpS` and `_vol`, or
/// `MediaControlCommand` with `MessageKeySkipSeconds` and `MessageKeyVolume`.
/// Logs the command; for command 5 it logs only the form. For command 13 it
/// also logs the setting in [`Log::caption_settings`], and answers with the
/// no-handler error with [`Log::caption_command_error`]. The volume of command
/// 5 is a 64-bit float in the legacy form. In the status form it is a 32-bit
/// float, as a real device sends it, or a 64-bit float when the value is too
/// large for a 32-bit float.
fn media_control(log: &Watched<Log>, msg: &Message<'_>, xid: u32, form: MediaForm) -> Vec<u8> {
    let (command, skip, volume) = match form {
        MediaForm::Status => ("MediaControlCommand", "MessageKeySkipSeconds", "MessageKeyVolume"),
        MediaForm::Legacy => ("_mcc", "_skpS", "_vol"),
    };
    let float = |key: &str| msg.field(key).and_then(Value::as_f64);
    if let Some(seconds) = float(skip) {
        log.lock().unwrap().skip = Some(seconds);
    }
    match msg.field(command).and_then(Value::as_i64).unwrap() {
        5 => {
            let vol = {
                let mut log = log.lock().unwrap();
                log.volume_reads.push(form);
                log.reply_volume.unwrap_or(0.25)
            };
            let wide = vol.is_finite() && vol.abs() > f64::from(f32::MAX);
            response(xid, |e| {
                e.dict(1, |e| {
                    e.str(volume);
                    if form == MediaForm::Legacy || wide {
                        e.float(vol);
                    } else {
                        e.float32(vol as f32);
                    }
                });
            })
        }
        6 => {
            log.lock().unwrap().volume = float(volume);
            response(xid, empty)
        }
        code => {
            let setting = (code == 13).then(|| {
                let keys = match form {
                    MediaForm::Status => ["MediaCaptionSetting", "_mcs"],
                    MediaForm::Legacy => ["_mcs", "MediaCaptionSetting"],
                };
                keys.into_iter()
                    .find_map(|key| Some((key, msg.field(key)?.clone().into_owned())))
            });
            let mut log = log.lock().unwrap();
            log.media.push(code);
            log.media_forms.push(form);
            let error = setting.is_some() && log.caption_command_error;
            if let Some(setting) = setting {
                log.caption_settings.push(setting);
            }
            drop(log);
            if error {
                no_handler_reply(xid)
            } else {
                response(xid, empty)
            }
        }
    }
}

/// Answer to `FetchUserAccountsEvent`. Sends the late events first.
async fn user_accounts(
    s: &mut impl DeviceIo,
    conn: &mut Connection,
    log: &Watched<Log>,
    xid: u32,
) -> Vec<u8> {
    if log.lock().unwrap().late_screen {
        for guide in [true, false] {
            send(s, conn, FrameType::E_OPACK, &screen_event(guide)).await;
        }
    }
    let late = {
        let log = log.lock().unwrap();
        log.late_now_playing.then_some(log.late_title)
    };
    if let Some(titled) = late {
        let ev = if titled {
            now_playing_event("Nocturne", 1)
        } else {
            empty_now_playing_event()
        };
        send(s, conn, FrameType::E_OPACK, &ev).await;
    }
    response(xid, |e| {
        e.dict(2, |e| {
            e.str("acc-1").str("Anna");
            e.str("acc-2").str("Ben");
        });
    })
}

async fn pair() -> (Credentials, PairedController) {
    let (client, device) = tokio::io::duplex(8192);
    let device = tokio::spawn(device_pair_setup(device));
    let prompt = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap();
    assert!(format!("{prompt:?}").contains("client_id"));
    let creds = prompt.finish(PIN).await.unwrap();
    let controller = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    (creds, controller)
}

fn options() -> ClientOptions {
    let mut options = ClientOptions::default();
    // Not reached when the fake answers.
    options.timeout = WAIT_LIMIT;
    options
}

/// Accepts TCP connections and runs a device session on each.
async fn listen(controller: PairedController, log: Arc<Watched<Log>>) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let device_log = log.clone();
    spawn_fake(&log, async move {
        while let Ok((tcp, _)) = listener.accept().await {
            spawn_fake(
                &device_log,
                device_session(tcp, controller.clone(), device_log.clone()),
            );
        }
    });
    addr
}
