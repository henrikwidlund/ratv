//! Guided device probe: how an Apple TV answers the messages that six planned changes want to
//! send (session, apps, media control, captions, text input, keys).
//!
//! ```text
//! RUST_LOG=ratv=trace cargo run -p ratv --features sensitive-logs --example plan_probe -- \
//!     <ip:port> <credentials file> <results file> <image folder> [first step]
//! ```
//!
//! The port is the one of the `_companion-link._tcp` service. `first step` starts the run at a
//! later step.
//! Each step says what to prepare and what to watch, waits for Enter, connects, sends its
//! messages and writes every message and the decoded answer to the results file. Then it asks
//! what happened on the TV and saves the answer.
//! The connect of each step sends the start messages of the library. Each step sends its own
//! messages after the connect.
//! The library log goes to `<results file>.log`. The client gives only parsed events, so the
//! content of the `MediaControlStatus`, `NowPlayingInfo` and `_tiC` events and of the
//! `_systemInfo` answer is only in that log, and only with `sensitive-logs` at `trace`.
//! The results file holds the text of the focused text field (step 8), and the log holds full
//! messages. Do not commit them.

// A test tool: lints that only matter for library code are off.
#![allow(clippy::pedantic, clippy::nursery)]

#[path = "common/credentials.rs"]
mod credentials;

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratv::Credentials;
use ratv::companion::opack::{self, Encoder, Value};
use ratv::companion::{
    Client, ClientOptions, Event, HidCommand, Message, MessageType, NowPlaying, Outgoing,
};
use ratv_codec::bplist;
use ratv_companion::message::{
    Interest, LaunchApp, TextInputStart, TextInputStop, TouchStart, event,
};
use ratv_companion::text_input::{self, TextInputCommand};
use tokio::sync::{broadcast, watch};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 14;
/// A bundle id that no device has.
const UNKNOWN_APP: &str = "com.example.ratv.NoSuchApp";
/// The app that the launch step opens.
const SETTINGS_APP: &str = "com.apple.TVSettings";
/// Text longer than this is not written in full.
const MAX_TEXT: usize = 200;
/// The app walk stops at this index.
const MAX_APPS: u32 = 500;
/// Time limit of a request that can have a large answer.
const LONG: Duration = Duration::from_secs(30);
/// Time limit of the other requests.
const SHORT: Duration = Duration::from_secs(8);

/// Events that the planned connect registers, in its order.
const REGISTER: [&str; 6] = [
    event::MEDIA_CONTROL,
    event::SIRI_STATUS,
    event::TV_SYSTEM_STATUS,
    event::SYSTEM_STATUS,
    event::SUPPORTED_ACTIONS,
    event::NOW_PLAYING_INFO,
];
/// Events that the planned close removes, in its order.
const DEREGISTER: [&str; 4] = [
    event::SUPPORTED_ACTIONS,
    event::NOW_PLAYING_INFO,
    event::SIRI_STATUS,
    event::MEDIA_CONTROL,
];

/// A request type with a fixed identifier. Its content is the OPACK value that it holds.
macro_rules! request {
    ($(#[$doc:meta])* $name:ident, $id:literal) => {
        $(#[$doc])*
        struct $name(Value<'static>);

        impl Outgoing for $name {
            const ID: &str = $id;
            const TYPE: MessageType = MessageType::Request;

            fn content(&self, e: &mut Encoder<'_>) {
                e.value(&self.0);
            }
        }
    };
}

request!(
    /// A request with an identifier that no device knows.
    UnknownRequest,
    "com.example.ratv.NoSuchRequest"
);
request!(TvRemoteSessionStop, "TVRCSessionStop");
request!(
    /// `_touchStop` with the touch id in `_i`.
    TouchStopWithId,
    "_touchStop"
);
request!(FetchMediaControlStatus, "FetchMediaControlStatus");
request!(MediaControlCommand, "MediaControlCommand");
request!(ToggleCaptions, "ToggleCaptions");
request!(
    /// `_hidC` with the key code and the button state as numbers.
    HidRaw,
    "_hidC"
);

/// The app list request with empty content.
struct FetchEmpty;

impl Outgoing for FetchEmpty {
    const ID: &str = "FetchLaunchableApplicationsEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(0, |_| {});
    }
}

/// The app list request for one page. The two numbers go as decimal text.
struct FetchPage {
    start: u32,
    count: u32,
}

impl Outgoing for FetchPage {
    const ID: &str = "FetchLaunchableApplicationsEvent";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(4, |e| {
            e.str("IncludeAppMetadataKey").bool(true);
            e.str("AppRangeStartingIndexKey")
                .str(&self.start.to_string());
            e.str("AppRangeCountKey").str(&self.count.to_string());
            e.str("UsePNG").bool(true);
        });
    }
}

/// An OPACK dictionary with text keys.
fn dict(pairs: &[(&'static str, Value<'static>)]) -> Value<'static> {
    Value::Dict(
        pairs
            .iter()
            .map(|(k, v)| (Value::Str((*k).into()), v.clone()))
            .collect(),
    )
}

fn hid(code: i64, state: i64) -> HidRaw {
    HidRaw(dict(&[
        ("_hBtS", Value::Int(state)),
        ("_hidC", Value::Int(code)),
    ]))
}

fn media_command(code: i64) -> MediaControlCommand {
    MediaControlCommand(dict(&[("MediaControlCommand", Value::Int(code))]))
}

/// How much of an answer goes to the results file.
#[derive(Clone, Copy, PartialEq)]
enum Show {
    /// The decoded answer.
    Full,
    /// Only the size. For answers that hold the app list.
    Size,
}

/// What one walk over the app list gave.
#[derive(Default)]
struct Walk {
    /// Bundle id per index. Never written to the results file.
    ids: Vec<String>,
    largest: usize,
}

struct Probe {
    addr: SocketAddr,
    credentials: Credentials,
    images: PathBuf,
    file: File,
    /// High half of `sourceRevision`.
    epoch: u32,
    /// Low half of the last `sourceRevision`.
    revision: u32,
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let (secs, ms) = (now.as_secs() % 86_400, now.subsec_millis());
        let line = format!(
            "{:02}:{:02}:{:02}.{ms:03}  {text}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60
        );
        println!("{line}");
        let _ = writeln!(self.file, "{line}");
    }

    /// Writes text to the results file only.
    fn file_only(&mut self, text: &str) {
        let _ = self.file.write_all(text.as_bytes());
    }

    async fn connect(&mut self, timeout: Duration) -> Res<Client> {
        let mut options = ClientOptions::default();
        options.timeout = timeout;
        let client = Client::connect(self.addr, &self.credentials, &options).await?;
        self.line("connected (the library sent its start messages)");
        Ok(client)
    }

    /// Writes the error that closed the connection, if it is closed.
    async fn check_closed(&mut self, client: &Client) {
        if client.is_connected() {
            return;
        }
        match tokio::time::timeout(Duration::from_secs(5), client.closed()).await {
            Ok(Some(err)) => self.line(&format!("connection closed, closed(): {err} ({err:?})")),
            Ok(None) => self.line("connection closed, closed(): no error"),
            Err(_) => self.line("connection closed, closed() gave no answer in 5 s"),
        }
    }

    /// Sends one request and logs the request and the answer. Returns the answer payload.
    async fn send<M: Outgoing + Sync>(
        &mut self,
        client: &Client,
        msg: &M,
        show: Show,
    ) -> Option<Vec<u8>> {
        self.line(&format!("-> request {}", describe(msg)));
        let start = Instant::now();
        let result = client.request(msg).await;
        let elapsed = start.elapsed();
        match result {
            Ok(bytes) => {
                self.line(&format!(
                    "<- answer payload {} bytes, after {elapsed:?}",
                    bytes.len()
                ));
                if show == Show::Full {
                    let mut text = String::new();
                    match opack::decode(&bytes) {
                        Ok(value) => {
                            text.push_str("  answer: ");
                            dump(&value, 2, &mut text);
                        }
                        Err(err) => {
                            let _ = writeln!(text, "  answer not decoded: {err}");
                        }
                    }
                    print!("{text}");
                    self.file_only(&text);
                }
                Some(bytes.to_vec())
            }
            Err(err) => {
                self.line(&format!("<- error: {err} ({err:?}), after {elapsed:?}"));
                self.check_closed(client).await;
                None
            }
        }
    }

    /// Queues one event and logs it. The device does not answer an event.
    async fn event<M: Outgoing + Sync>(&mut self, client: &Client, msg: &M) {
        self.line(&format!("-> event {}", describe(msg)));
        if let Err(err) = client.send_event(msg).await {
            self.line(&format!("   not queued: {err} ({err:?})"));
            self.check_closed(client).await;
        }
    }

    /// Logs every parsed event and every change of the now playing value for `time`.
    async fn record(
        &mut self,
        client: &Client,
        events: &mut broadcast::Receiver<Event>,
        playing: &mut watch::Receiver<NowPlaying>,
        time: Duration,
    ) {
        self.line(&format!("recording events for {time:?}"));
        let end = tokio::time::Instant::now() + time;
        let (mut events_open, mut playing_open) = (true, true);
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(end) => break,
                result = events.recv(), if events_open => match result {
                    Ok(event) => self.line(&format!("<- event {event:?}")),
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        self.line(&format!("<- {n} events missed"));
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        events_open = false;
                        self.line("event channel closed");
                    }
                },
                result = playing.changed(), if playing_open => match result {
                    Ok(()) => {
                        let text = playing_text(&playing.borrow_and_update());
                        self.line(&format!("<- now playing event: {text}"));
                    }
                    Err(_) => playing_open = false,
                },
            }
        }
        self.check_closed(client).await;
    }

    /// Part 1: the start and close messages of the session plan, and an unknown request.
    async fn session(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        for name in REGISTER {
            let interest = Interest {
                register: &[name],
                deregister: &[],
            };
            self.event(&client, &interest).await;
        }
        self.record(&client, &mut events, &mut playing, Duration::from_secs(2))
            .await;

        self.line("`_touchStart` and `_tiStart` are the second ones of this connection");
        let touch = self.send(&client, &TouchStart::default(), Show::Full).await;
        let id = touch.as_deref().and_then(touch_id);
        match &id {
            Some((value, place)) => self.line(&format!("touch id {} at {place}", inline(value))),
            None => self.line("no `_i` in the `_touchStart` answer"),
        }
        self.send(&client, &TextInputStart, Show::Full).await;
        self.send(&client, &UnknownRequest(dict(&[])), Show::Full)
            .await;

        self.line("close messages of the plan");
        self.send(&client, &TvRemoteSessionStop(dict(&[])), Show::Full)
            .await;
        for name in DEREGISTER {
            let interest = Interest {
                register: &[],
                deregister: &[name],
            };
            self.event(&client, &interest).await;
        }
        self.send(&client, &TextInputStop, Show::Full).await;
        match id {
            Some((value, _)) => {
                let stop = TouchStopWithId(dict(&[("_i", value)]));
                self.send(&client, &stop, Show::Full).await;
            }
            None => self.line("`_touchStop` with `_i` not sent: no touch id"),
        }
        self.record(&client, &mut events, &mut playing, Duration::from_secs(1))
            .await;
        client.close().await?;
        Ok(())
    }

    /// Step A1 of the apps plan: 16 apps with images in one request.
    async fn apps_page(&mut self) -> Res<()> {
        let client = self.connect(LONG).await?;
        let page = FetchPage {
            start: 0,
            count: 16,
        };
        if let Some(payload) = self.send(&client, &page, Show::Size).await {
            let entries = opack::decode(&payload)
                .ok()
                .and_then(|v| Some(v.get("_c")?.get("AppInfos")?.as_dict()?.len()));
            self.line(&format!("entries in AppInfos: {entries:?}"));
        }
        self.check_closed(&client).await;
        client.close().await?;
        Ok(())
    }

    /// One request per index until `AppInfos` is empty or the index reaches `AppCountKey`.
    /// With `save`, each image goes to a file named by its index.
    async fn walk(&mut self, client: &Client, save: bool) -> Walk {
        let mut walk = Walk::default();
        let start = Instant::now();
        for index in 0..MAX_APPS {
            let page = FetchPage {
                start: index,
                count: 1,
            };
            let sent = Instant::now();
            let Some(payload) = self.send(client, &page, Show::Size).await else {
                self.line(&format!("index {index}: failed, walk stopped"));
                break;
            };
            let elapsed = sent.elapsed();
            walk.largest = walk.largest.max(payload.len());
            let Ok(value) = opack::decode(&payload) else {
                self.line(&format!("index {index}: answer not decoded, walk stopped"));
                break;
            };
            let content = value.get("_c");
            let total = content
                .and_then(|c| c.get("AppCountKey"))
                .and_then(Value::as_i64);
            let infos = content
                .and_then(|c| c.get("AppInfos"))
                .and_then(Value::as_dict);
            let Some((id, info)) = infos.and_then(<[_]>::first) else {
                let kind = if infos.is_some() { "empty" } else { "missing" };
                self.line(&format!(
                    "index {index}: AppInfos {kind}, AppCountKey {total:?}"
                ));
                break;
            };
            let entries = infos.map_or(0, <[_]>::len);
            let id = id.as_str().unwrap_or_default();
            let number = |key| info.get(key).and_then(Value::as_i64);
            let (kind, genre) = (number("ApplicationTypeKey"), number("ApplicationGenreKey"));
            let image = match info.get("ImageKey").and_then(Value::as_bytes) {
                Some(bytes) => {
                    let (format, ext) = signature(bytes);
                    let mut text = format!("image {} bytes, {format}", bytes.len());
                    if save {
                        let name = format!("{index}.{ext}");
                        match std::fs::write(self.images.join(&name), bytes) {
                            Ok(()) => text.push_str(&format!(", saved as {name}")),
                            Err(err) => text.push_str(&format!(", not saved: {err}")),
                        }
                    }
                    text
                }
                None => "no image data".to_owned(),
            };
            let apple = id.starts_with("com.apple.");
            self.line(&format!(
                "index {index}: {} bytes, {elapsed:?}, {entries} entries, AppCountKey \
                 {total:?}, type {kind:?}, genre {genre:?}, Apple system app: {apple}, {image}",
                payload.len()
            ));
            walk.ids.push(id.to_owned());
            if total.is_some_and(|total| i64::from(index) + 1 >= total) {
                break;
            }
        }
        self.line(&format!(
            "walk done: {} apps, largest answer {} bytes, {:?} in total",
            walk.ids.len(),
            walk.largest,
            start.elapsed()
        ));
        walk
    }

    /// Steps A2 to A4 of the apps plan. Writes counts only, no bundle id.
    async fn apps_walk(&mut self) -> Res<()> {
        let client = self.connect(LONG).await?;
        self.line("first walk, images saved");
        let first = self.walk(&client, true).await;
        self.line("second walk");
        let second = self.walk(&client, false).await;
        let differ = first
            .ids
            .iter()
            .zip(&second.ids)
            .filter(|(a, b)| a != b)
            .count()
            + first.ids.len().abs_diff(second.ids.len());
        if differ == 0 {
            self.line("second walk: same bundle id at each index");
        } else {
            self.line(&format!("second walk: differs at {differ} indexes"));
        }

        if let Some(payload) = self.send(&client, &FetchEmpty, Show::Size).await {
            // The answer to the empty request maps each bundle id to the app name.
            let value = opack::decode(&payload).ok();
            let list: Vec<&str> = value
                .as_ref()
                .and_then(|v| v.get("_c")?.as_dict())
                .map(|pairs| pairs.iter().filter_map(|(k, _)| k.as_str()).collect())
                .unwrap_or_default();
            let only_walk = first
                .ids
                .iter()
                .filter(|id| !list.contains(&id.as_str()))
                .count();
            let only_list = list
                .iter()
                .filter(|id| !first.ids.iter().any(|w| w == *id))
                .count();
            self.line(&format!(
                "walk: {} bundle ids, request with empty content: {} bundle ids, only in the \
                 walk: {only_walk}, only in the request with empty content: {only_list}",
                first.ids.len(),
                list.len()
            ));
        }
        self.check_closed(&client).await;
        client.close().await?;
        Ok(())
    }

    /// Step A5 of the apps plan: `_launchApp` with a known and an unknown bundle id.
    async fn launch(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        self.send(&client, &LaunchApp::BundleId(SETTINGS_APP), Show::Full)
            .await;
        let note = ask(
            "Look at the TV: did Settings open? Type what you saw. Then press Enter: the probe \
             sends the unknown id.",
        )
        .await;
        self.line(&format!("note after the known id: {note}"));
        self.send(&client, &LaunchApp::BundleId(UNKNOWN_APP), Show::Full)
            .await;
        let note = ask(
            "Look at the TV: did anything change after the unknown id? Type what you saw. Then \
             press Enter: the probe presses Home to leave Settings.",
        )
        .await;
        self.line(&format!("note after the unknown id: {note}"));
        self.line("-> Home key press, to leave Settings");
        if let Err(err) = client.press(HidCommand::Home).await {
            self.line(&format!("<- error: {err} ({err:?})"));
        }
        self.check_closed(&client).await;
        client.close().await?;
        Ok(())
    }

    /// Part 2, first step: the status fetch and the flag events.
    async fn media_status(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.line(&format!(
            "flags from the connect (`_iMC`): {:?}",
            client.media_controls()
        ));
        let status = Interest {
            register: &[event::MEDIA_CONTROL_STATUS],
            deregister: &[],
        };
        self.event(&client, &status).await;
        self.send(&client, &FetchMediaControlStatus(dict(&[])), Show::Full)
            .await;
        let legacy = Interest {
            register: &[event::MEDIA_CONTROL],
            deregister: &[],
        };
        self.event(&client, &legacy).await;
        self.line(
            "an `_iMC` event shows as Event::MediaControl; a `MediaControlStatus` event shows \
             only in the log file (\"ignoring device event\" at debug, content at trace)",
        );
        self.record(&client, &mut events, &mut playing, Duration::from_secs(5))
            .await;
        client.close().await?;
        Ok(())
    }

    /// Part 2, second step: pause, play and volume get as `MediaControlCommand`.
    async fn media_commands(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.line(&format!(
            "now playing after connect: {}",
            playing_text(&playing.borrow_and_update())
        ));
        let status = Interest {
            register: &[event::MEDIA_CONTROL_STATUS],
            deregister: &[],
        };
        self.event(&client, &status).await;
        let wait = Duration::from_secs(3);
        self.line("command 2: pause");
        self.send(&client, &media_command(2), Show::Full).await;
        self.record(&client, &mut events, &mut playing, wait).await;
        self.line("command 1: play");
        self.send(&client, &media_command(1), Show::Full).await;
        self.record(&client, &mut events, &mut playing, wait).await;
        self.line("command 5: get volume");
        self.send(&client, &media_command(5), Show::Full).await;
        client.close().await?;
        Ok(())
    }

    /// Part 3: `ToggleCaptions` with the wanted state, then with the other state.
    async fn captions(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.line(
            "`_sv` of the device: not available from the client; search the log file for `_sv` \
             in the `_systemInfo` answer (needs sensitive-logs at trace)",
        );
        // The now playing event can come a moment after the connect.
        self.record(&client, &mut events, &mut playing, Duration::from_secs(2))
            .await;
        let state = playing.borrow_and_update().captions_enabled;
        self.line(&format!(
            "caption state of the now playing event: {state:?}; {}",
            playing_text(&playing.borrow())
        ));
        if state.is_none() {
            self.line("caption state not known: the probe sends \"YES\" first");
        }
        let first = !state.unwrap_or(false);
        for (round, enabled) in [first, !first].into_iter().enumerate() {
            let text = if enabled { "YES" } else { "NO" };
            let toggle = ToggleCaptions(dict(&[("CaptionsEnabled", Value::Str(text.into()))]));
            self.send(&client, &toggle, Show::Full).await;
            self.record(&client, &mut events, &mut playing, Duration::from_secs(5))
                .await;
            let state = playing.borrow().captions_enabled;
            self.line(&format!("caption state after \"{text}\": {state:?}"));
            if round == 0 {
                let note = ask(
                    "Look at the TV: did the subtitles change? Type what you saw. Then press \
                     Enter: the probe sends the other state to restore.",
                )
                .await;
                self.line(&format!("note after \"{text}\": {note}"));
            }
        }
        client.close().await?;
        Ok(())
    }

    /// Sends `_tiStart` and reads the text session of its answer. With `full`, the decoded
    /// `_tiD` archive goes to the results file.
    async fn text_start(&mut self, client: &Client, full: bool) -> Option<TextSession> {
        let payload = self.send(client, &TextInputStart, Show::Full).await?;
        let msg = Message::decode(&payload).ok()?;
        if full && let Some(data) = msg.field("_tiD").and_then(Value::as_bytes) {
            let mut text = String::new();
            match bplist::decode(data) {
                Ok(archive) => {
                    text.push_str("  `_tiD` archive: ");
                    plist_dump(&archive, 2, &mut text);
                }
                Err(err) => {
                    let _ = writeln!(text, "  `_tiD` not decoded: {err}");
                }
            }
            self.file_only(&text);
        }
        match text_session(&msg) {
            Ok(Some(session)) => {
                self.line(&format!(
                    "text session: uuid {} bytes, text before the cursor: {} characters, {} \
                     UTF-16 code units",
                    session.uuid.len(),
                    session.text.chars().count(),
                    session.text.encode_utf16().count()
                ));
                Some(session)
            }
            Ok(None) => {
                self.line("no `_tiD` in the answer");
                None
            }
            Err(err) => {
                self.line(&format!("text session not read: {err}"));
                None
            }
        }
    }

    /// Reads the text field with a repeated `_tiStart`. Without a session in its answer, it
    /// sends `_tiStop` and `_tiStart`.
    async fn text_read(&mut self, client: &Client, full: bool) -> Option<TextSession> {
        if let Some(session) = self.text_start(client, full).await {
            return Some(session);
        }
        self.line("repeated `_tiStart` gave no session: `_tiStop`, then `_tiStart`");
        self.send(client, &TextInputStop, Show::Full).await;
        self.text_start(client, full).await
    }

    /// Part 5: the text session, the text events and text edits in the form of the plan.
    async fn text(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.line("`_tiStart` (the second one of this connection: the connect sent the first)");
        self.text_start(&client, true).await;
        println!();
        println!("Now type two letters on the on-screen keyboard with the Siri Remote.");
        self.line(
            "the owner types two letters; a `_tiC` event of the device shows only in the log \
             file",
        );
        self.record(&client, &mut events, &mut playing, Duration::from_secs(20))
            .await;
        let Some(mut session) = self.text_read(&client, true).await else {
            self.line("no text session: no edit sent");
            client.close().await?;
            return Ok(());
        };
        let edits = [
            ("insert \"ab\"", 0, "ab"),
            ("delete 1", 1, ""),
            ("insert an emoji of two UTF-16 code units", 0, "\u{1F600}"),
            ("delete 1 after the emoji", 1, ""),
        ];
        for (name, deletion, insertion) in edits {
            self.revision += 1;
            let revision = (u64::from(self.epoch) << 32 | u64::from(self.revision)).cast_signed();
            self.line(&format!(
                "edit: {name} (deletionCount {deletion}, insertionText {} UTF-16 code units, \
                 sourceRevision {revision})",
                insertion.encode_utf16().count()
            ));
            let data = text_edit(&session.uuid, deletion, insertion, revision);
            self.event(&client, &TextInputCommand { data: &data }).await;
            self.record(&client, &mut events, &mut playing, Duration::from_secs(2))
                .await;
            if let Some(new) = self.text_read(&client, false).await {
                session = new;
            }
        }
        client.close().await?;
        Ok(())
    }

    /// Part 4: one key as button down and button up, each a request.
    async fn key(&mut self, code: i64) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.send(&client, &hid(code, 1), Show::Full).await;
        self.send(&client, &hid(code, 2), Show::Full).await;
        self.record(&client, &mut events, &mut playing, Duration::from_secs(3))
            .await;
        client.close().await?;
        Ok(())
    }

    /// Part 4: a click of the left arrow as one message with state 0.
    async fn click(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.send(&client, &hid(HidCommand::Left as i64, 0), Show::Full)
            .await;
        self.record(&client, &mut events, &mut playing, Duration::from_secs(2))
            .await;
        client.close().await?;
        Ok(())
    }

    async fn run_step(&mut self, n: u32) -> Res<()> {
        match n {
            1 => self.session().await,
            2 => self.apps_page().await,
            3 => self.apps_walk().await,
            4 => self.launch().await,
            5 => self.media_status().await,
            6 => self.media_commands().await,
            7 => self.captions().await,
            8 => self.text().await,
            9 => self.key(15).await,
            10 => self.key(16).await,
            11 => self.key(17).await,
            12 => self.key(18).await,
            13 => self.click().await,
            _ => self.key(19).await,
        }
    }
}

/// Session UUID and text before the cursor of a text field payload.
struct TextSession {
    uuid: Vec<u8>,
    text: String,
}

/// The text session in `_tiD` of `msg`, read with the library reader. `None` without a
/// `_tiD`.
fn text_session(msg: &Message<'_>) -> Result<Option<TextSession>, ratv_companion::Error> {
    let Some(payload) = text_input::payload(msg)? else {
        return Ok(None);
    };
    let uuid = payload
        .uuid
        .ok_or(ratv_companion::Error::InvalidField("sessionUUID"))?;
    Ok(Some(TextSession {
        uuid: uuid.to_vec(),
        text: payload.document.map(|d| d.before).unwrap_or_default(),
    }))
}

/// The identifier and the content of a message on one line.
fn describe<M: Outgoing>(msg: &M) -> String {
    let mut content = Vec::new();
    msg.content(&mut Encoder::new(&mut content));
    match opack::decode(&content) {
        Ok(value) => format!("{} {}", M::ID, inline(&value)),
        Err(err) => format!("{} (content not decoded: {err})", M::ID),
    }
}

/// The touch id of a `_touchStart` answer and the place where it was found.
fn touch_id(payload: &[u8]) -> Option<(Value<'static>, &'static str)> {
    let value = opack::decode(payload).ok()?;
    if let Some(id) = value.get("_c").and_then(|c| c.get("_i")) {
        return Some((id.clone().into_owned(), "`_i` of the content (`_c`)"));
    }
    let id = value.get("_i")?;
    Some((id.clone().into_owned(), "`_i` of the top level"))
}

/// The fields of the now playing value that the probe needs. No title.
fn playing_text(playing: &NowPlaying) -> String {
    format!(
        "state {:?}, rate {:?}, captions_enabled {:?}",
        playing.state, playing.rate, playing.captions_enabled
    )
}

/// The archive of one text operation in the form of the text input plan: `deletionCount` and
/// `insertionText` only when set, both autofill flags false, and `sourceRevision`.
fn text_edit(uuid: &[u8], deletion: i64, insertion: &str, revision: i64) -> Vec<u8> {
    use bplist::Value as P;
    let class = |name: &'static str| {
        P::Dict(vec![
            ("$classname".into(), P::from(name)),
            (
                "$classes".into(),
                P::Array(vec![P::from(name), P::from("NSObject")]),
            ),
        ])
    };
    let mut output = Vec::new();
    if deletion != 0 {
        output.push(("deletionCount".into(), P::Int(deletion)));
    }
    if !insertion.is_empty() {
        output.push(("insertionText".into(), P::Uid(3)));
    }
    output.push(("$class".into(), P::Uid(4)));
    let operations = vec![
        ("keyboardOutput".into(), P::Uid(2)),
        ("targetSessionUUID".into(), P::Uid(5)),
        ("isExplicitAutoFillInvocation".into(), P::Bool(false)),
        ("isAutoFillTextOperation".into(), P::Bool(false)),
        ("sourceRevision".into(), P::Int(revision)),
        ("$class".into(), P::Uid(7)),
    ];
    P::Dict(vec![
        ("$version".into(), P::Int(100_000)),
        ("$archiver".into(), P::from("RTIKeyedArchiver")),
        (
            "$top".into(),
            P::Dict(vec![("textOperations".into(), P::Uid(1))]),
        ),
        (
            "$objects".into(),
            P::Array(vec![
                P::from("$null"),
                P::Dict(operations),
                P::Dict(output),
                P::from(insertion),
                class("TIKeyboardOutput"),
                P::Dict(vec![
                    ("NS.uuidbytes".into(), P::from(uuid)),
                    ("$class".into(), P::Uid(6)),
                ]),
                class("NSUUID"),
                class("RTITextOperations"),
            ]),
        ),
    ])
    .encode()
}

/// A short value on one line, for requests and dictionary keys.
fn inline(value: &Value<'_>) -> String {
    match value {
        Value::Str(s) => format!("{s:?}"),
        Value::Data(bytes) => format!("data, {} bytes", bytes.len()),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(inline).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Dict(pairs) => {
            let pairs: Vec<String> = pairs
                .iter()
                .map(|(k, v)| format!("{}: {}", inline(k), inline(v)))
                .collect();
            format!("{{{}}}", pairs.join(", "))
        }
        other => format!("{other:?}"),
    }
}

/// The image format that the first bytes show, and its file extension.
fn signature(bytes: &[u8]) -> (&'static str, &'static str) {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("PNG", "png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        ("JPEG", "jpg")
    } else {
        ("no PNG or JPEG signature", "bin")
    }
}

fn head(bytes: &[u8]) -> String {
    bytes.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// Writes the OPACK value tree to `out`, with the type of each value. A data value is shown as
/// its length and its first 16 bytes.
fn dump(value: &Value<'_>, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    match value {
        Value::Dict(pairs) => {
            let _ = writeln!(out, "dict, {} entries", pairs.len());
            for (key, child) in pairs {
                let _ = write!(out, "{pad}{}: ", inline(key));
                dump(child, depth + 1, out);
            }
        }
        Value::Array(items) => {
            let _ = writeln!(out, "array, {} items", items.len());
            for (i, child) in items.iter().enumerate() {
                let _ = write!(out, "{pad}[{i}]: ");
                dump(child, depth + 1, out);
            }
        }
        Value::Data(bytes) => {
            let _ = writeln!(out, "data, {} bytes, starts {}", bytes.len(), head(bytes));
        }
        Value::Str(text) if text.len() > MAX_TEXT => {
            let start: String = text.chars().take(64).collect();
            let _ = writeln!(out, "text, {} bytes, starts {start:?}", text.len());
        }
        Value::Str(text) => {
            let _ = writeln!(out, "text {text:?}");
        }
        other => {
            let _ = writeln!(out, "{other:?}");
        }
    }
}

/// Writes the plist value tree to `out`, as [`dump`] does for OPACK.
fn plist_dump(value: &bplist::Value<'_>, depth: usize, out: &mut String) {
    use bplist::Value as P;
    let pad = "  ".repeat(depth);
    match value {
        P::Dict(pairs) => {
            let _ = writeln!(out, "dict, {} entries", pairs.len());
            for (key, child) in pairs {
                let _ = write!(out, "{pad}{key:?}: ");
                plist_dump(child, depth + 1, out);
            }
        }
        P::Array(items) => {
            let _ = writeln!(out, "array, {} items", items.len());
            for (i, child) in items.iter().enumerate() {
                let _ = write!(out, "{pad}[{i}]: ");
                plist_dump(child, depth + 1, out);
            }
        }
        P::Data(bytes) => {
            let _ = writeln!(out, "data, {} bytes, starts {}", bytes.len(), head(bytes));
        }
        P::String(text) if text.len() > MAX_TEXT => {
            let start: String = text.chars().take(64).collect();
            let _ = writeln!(out, "text, {} bytes, starts {start:?}", text.len());
        }
        P::String(text) => {
            let _ = writeln!(out, "text {text:?}");
        }
        other => {
            let _ = writeln!(out, "{other:?}");
        }
    }
}

/// Prints `prompt` and reads one line. Reads off the runtime thread, so the connection stays
/// alive.
async fn ask(prompt: &str) -> String {
    println!();
    println!("{prompt}");
    print!("> ");
    let _ = std::io::stdout().flush();
    tokio::task::spawn_blocking(|| {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        line.trim().to_owned()
    })
    .await
    .unwrap_or_default()
}

/// Name of a step, what to prepare for it and what to watch.
fn step_text(n: u32) -> (&'static str, &'static str, &'static str) {
    const HOME: &str = "TV awake, Home Screen in front.";
    const NOTHING: &str = "Nothing visible should change.";
    match n {
        1 => (
            "session: one `_interest` event per name, `_touchStart`, `_tiStart`, an unknown \
             request, then `TVRCSessionStop`, `_interest` removals, `_tiStop`, `_touchStop` \
             with the touch id",
            HOME,
            NOTHING,
        ),
        2 => (
            "apps: 16 apps with images in one request (the connection is expected to close)",
            HOME,
            NOTHING,
        ),
        3 => (
            "apps: one app per request for every index, two walks, then the request with \
             empty content",
            HOME,
            "Nothing visible should change. The step can take a minute. After it, open three \
             of the saved images and check that they are app icons.",
        ),
        4 => (
            "apps: `_launchApp` with the Settings app, then with an unknown bundle id",
            HOME,
            "Settings should open. The probe then asks what you saw and sends the unknown id. \
             It asks again and then presses Home to leave Settings.",
        ),
        5 => (
            "media control: `FetchMediaControlStatus` and the flag events",
            "TV awake. A video plays, or the Home Screen is in front; say which in the note.",
            NOTHING,
        ),
        6 => (
            "media control: `MediaControlCommand` pause, 3 s, play, then volume get",
            "Start a video in a player app (for example the TV app). It must be playing.",
            "The video should pause, and play again after about 3 s.",
        ),
        7 => (
            "captions: `ToggleCaptions` with the wanted state, 5 s, then the other state",
            "A video with subtitles in its audio and subtitle menu must be playing. A scene \
             with speech helps.",
            "The subtitles should turn on or off. The probe then asks what you saw and sends \
             the other state, which should restore them.",
        ),
        8 => (
            "text: `_tiStart`, 20 s of text events, then edits: insert \"ab\", delete 1, \
             insert an emoji, delete 1",
            "Open a search field (not a password field) and focus it, so the on-screen \
             keyboard shows. Leave it empty. Have the Siri Remote ready.",
            "When the probe says so, type two letters on the on-screen keyboard with the Siri \
             Remote, within 20 s. Then watch the field: \"ab\" is added, \"b\" is deleted, an \
             emoji is added, and one delete follows. Note what that last delete removed.",
        ),
        9 => (
            "key: `_hidC` 15 down and up (the iPhone names it PageUp)",
            "Open a long list or a long page and scroll down a little.",
            "The list may move up one page.",
        ),
        10 => (
            "key: `_hidC` 16 down and up (the iPhone names it PageDown)",
            "Open a long list or a long page, at its top.",
            "The list may move down one page.",
        ),
        11 => (
            "key: `_hidC` 17 down and up (the iPhone names it Guide)",
            "Any screen. An app with a TV guide if there is one.",
            "A guide may open.",
        ),
        12 => (
            "key: `_hidC` 18 down and up (the iPhone names it Mute)",
            "Play something with sound.",
            "The sound may be muted. If it is, unmute it with your own remote after the step.",
        ),
        13 => (
            "key: one `_hidC` click (state 0) of the left arrow",
            "Home Screen in front. Move the focus to an app that is not in the first column.",
            "The focus should move one app to the left, one time.",
        ),
        _ => (
            "key: `_hidC` 19 down and up (the iPhone names it Power)",
            "TV awake, Home Screen in front. Skip this step if the TV must stay awake.",
            "The TV may go to sleep, or Control Center may open. The connection may close.",
        ),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [addr, credentials, results, images, rest @ ..] = args.as_slice() else {
        return Err(
            "usage: plan_probe <ip:port> <credentials file> <results file> <image folder> \
             [first step]"
                .into(),
        );
    };
    let first: u32 = rest.first().map_or(Ok(1), |n| n.parse())?;
    let open = |path: &str| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    };
    let log = format!("{results}.log");
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_ansi(false)
        .with_writer(Mutex::new(open(&log)?))
        .init();
    std::fs::create_dir_all(images)?;
    // Any value that is not 0 works as the high half of `sourceRevision`.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    let mut probe = Probe {
        addr: addr.parse()?,
        credentials: credentials::load(credentials)?,
        images: PathBuf::from(images),
        file: open(results)?,
        epoch: nanos | 1,
        revision: 0,
    };
    probe.line("plan probe, times in UTC");
    probe.line(
        "each step connects with the library as it is: the connect sends `_systemInfo`, \
         `_touchStart`, `_sessionStart`, `TVRCSessionStart`, `_tiStart`, one `_interest` event \
         with six names, `FetchAttentionState`, `FetchSupportedActionsEvent`, \
         `FetchCurrentNowPlayingInfoEvent` and `FetchSiriStatus`; the messages of a step come \
         after them",
    );
    probe.line(&format!("library log: {log}"));

    for n in first..=STEPS {
        let (name, prepare, watch) = step_text(n);
        println!();
        println!("=== Step {n} of {STEPS}: {name}");
        println!("Prepare: {prepare}");
        println!("Watch: {watch}");
        let key = ask(
            "Press Enter to run this step. Type s and press Enter to skip it. Type q and press \
             Enter to stop the probe.",
        )
        .await;
        probe.line(&format!("=== Step {n} of {STEPS}: {name}"));
        match key.as_str() {
            "q" => {
                probe.line("stopped by the owner");
                break;
            }
            "s" => {
                probe.line("skipped");
                continue;
            }
            _ => {}
        }
        if let Err(err) = probe.run_step(n).await {
            probe.line(&format!("step failed: {err} ({err:?})"));
        }
        let note = ask(
            "What happened on the TV? Type it and press Enter (Enter alone = nothing to note).",
        )
        .await;
        probe.line(&format!("what happened: {note}"));
    }
    probe.line("done");
    Ok(())
}
