//! Second guided device probe: text events with registration, the unit of `deletionCount`, the
//! direction of `ToggleCaptions`, key code 19 (held, and while the device sleeps), the text data
//! of a password field (step 8), and a delete with the cursor in the middle of the text (step 9).
//!
//! ```text
//! RUST_LOG=ratv=trace cargo run -p ratv --features sensitive-logs --example probe2 -- \
//!     <ip:port> <credentials file> <results file> [first step]
//! ```
//!
//! The port is the one of the `_companion-link._tcp` service. `first step` starts the run at a
//! later step.
//! Each step says what to prepare and what to watch, waits for Enter, connects, sends its
//! messages and writes every message and the decoded answer to the results file. Then it asks
//! what happened on the TV and saves the answer.
//! The connect of each step sends the start messages of the library. Each step sends its own
//! messages after the connect.
//! The client gives only parsed events. The probe reads the `received` trace lines of the
//! library to see every event id and the content of text messages, so it needs
//! `sensitive-logs`. The library log goes to `<results file>.log`.
//! The results file holds the text of the focused text field, and the log holds full messages.
//! Do not commit them. Put them under `docs/handover-files/`, which git ignores. Type only
//! dummy text into the password field of step 8.
//! Lines that start with `RESULT` after the time hold the answers of steps 8 and 9.

// A test tool: lints that only matter for library code are off.
#![allow(clippy::pedantic, clippy::nursery)]

#[path = "common/credentials.rs"]
mod credentials;

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratv::Credentials;
use ratv::companion::opack::{self, Encoder, Value};
use ratv::companion::{Client, ClientOptions, Event, Message, MessageType, NowPlaying, Outgoing};
use ratv_codec::bplist;
use ratv_companion::message::{Interest, TextInputStart, TextInputStop};
use ratv_companion::text_input::{self, TextEdit, TextInputCommand, TextPayload};
use tokio::sync::{broadcast, mpsc, watch};
use tracing_subscriber::Layer as _;
use tracing_subscriber::layer::{Context, SubscriberExt as _};
use tracing_subscriber::util::SubscriberInitExt as _;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 9;
/// Text longer than this is not written in full.
const MAX_TEXT: usize = 200;
/// Time limit of a request.
const SHORT: Duration = Duration::from_secs(8);
/// The text events that steps 1, 2, 8 and 9 register.
const TEXT_EVENTS: [&str; 3] = ["_tiStarted", "_tiStopped", "_tiC"];
/// The key code that the iPhone names Power.
const CODE_19: i64 = 19;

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

request!(ToggleCaptions, "ToggleCaptions");
request!(
    /// `_hidC` with the key code and the button state as numbers.
    HidRaw,
    "_hidC"
);

/// The app list request with images for `count` apps from `start`. The numbers go as text.
struct FetchPage {
    start: i64,
    count: i64,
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

/// The time of day (UTC) with milliseconds.
fn stamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let (secs, ms) = (now.as_secs() % 86_400, now.subsec_millis());
    format!(
        "{:02}:{:02}:{:02}.{ms:03}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

/// A message that the library received, read from its `received` trace lines.
struct Received {
    time: String,
    /// The Debug text of the message type, for example `Some(Event)`.
    kind: String,
    id: Option<String>,
    /// The Debug text of the whole message. Only for `_tiC` events and for messages with `_tiD`.
    content: Option<String>,
}

/// A tracing layer that passes the `received` trace lines of the library to the probe. The
/// library writes two lines per message: one with `id` and `kind`, then one with `msg` (with
/// `sensitive-logs`).
struct Tap {
    tx: mpsc::UnboundedSender<Received>,
    /// `kind` and `id` of the last first line.
    last: Mutex<Option<(String, Option<String>)>>,
}

#[derive(Default)]
struct Fields {
    message: Option<String>,
    kind: Option<String>,
    id: Option<String>,
    msg: Option<String>,
}

impl tracing::field::Visit for Fields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let slot = match field.name() {
            "message" => &mut self.message,
            "kind" => &mut self.kind,
            "id" => &mut self.id,
            "msg" => &mut self.msg,
            _ => return,
        };
        *slot = Some(format!("{value:?}"));
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Tap {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        if fields.message.as_deref() != Some("received") {
            return;
        }
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(kind) = fields.kind {
            // The id comes as `Some("name")` or `None`.
            let id = fields
                .id
                .and_then(|id| Some(id.strip_prefix("Some(\"")?.strip_suffix("\")")?.to_owned()));
            if kind.contains("Event") {
                let _ = self.tx.send(Received {
                    time: stamp(),
                    kind: kind.clone(),
                    id: id.clone(),
                    content: None,
                });
            }
            *last = Some((kind, id));
        } else if let Some(msg) = fields.msg {
            let (kind, id) = last.take().unwrap_or_else(|| ("unknown".to_owned(), None));
            let text_event = kind.contains("Event") && id.as_deref() == Some("_tiC");
            if text_event || msg.contains("Str(\"_tiD\")") {
                let _ = self.tx.send(Received {
                    time: stamp(),
                    kind,
                    id,
                    content: Some(msg),
                });
            }
        }
    }
}

/// The bytes of each `Data([..])` in the Debug text of an OPACK value, with its place.
fn data_blobs(debug: &str) -> Vec<(usize, Vec<u8>)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = debug[from..].find("Data([") {
        let start = from + at + "Data([".len();
        let Some(len) = debug[start..].find(']') else {
            break;
        };
        let bytes = debug[start..start + len]
            .split(", ")
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect();
        out.push((from + at, bytes));
        from = start + len;
    }
    out
}

/// The Debug text with each `Data([..])` shown as its length.
fn short_debug(debug: &str) -> String {
    let mut out = String::new();
    let mut from = 0;
    while let Some(at) = debug[from..].find("Data([") {
        let start = from + at + "Data([".len();
        let Some(len) = debug[start..].find(']') else {
            break;
        };
        let count = debug[start..start + len]
            .split(", ")
            .filter(|s| !s.is_empty())
            .count();
        out.push_str(&debug[from..from + at]);
        let _ = write!(out, "Data({count} bytes");
        from = start + len + 1;
    }
    out.push_str(&debug[from..]);
    out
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

/// The text session of `_tiD` bytes, read with the library reader.
fn session_of(data: &[u8]) -> Option<TextSession> {
    let mut buf = Vec::new();
    Encoder::new(&mut buf).dict(1, |e| {
        e.str("_c").dict(1, |e| {
            e.str("_tiD").data(data);
        });
    });
    let msg = Message::decode(&buf).ok()?;
    text_session(&msg).ok().flatten()
}

/// The text data of `_tiD` bytes with `_tiV` `version`, read with the library reader.
fn payload_of(data: &[u8], version: Option<i64>) -> Option<TextPayload> {
    let mut buf = Vec::new();
    Encoder::new(&mut buf).dict(1, |e| {
        e.str("_c").dict(1 + usize::from(version.is_some()), |e| {
            e.str("_tiD").data(data);
            if let Some(version) = version {
                e.str("_tiV").int(version);
            }
        });
    });
    let msg = Message::decode(&buf).ok()?;
    text_input::payload(&msg).ok().flatten()
}

/// `_tiV` in the Debug text of a message.
fn version_in(debug: &str) -> Option<i64> {
    let rest = debug.split_once("Str(\"_tiV\"), Int(")?.1;
    rest.split_once(')')?.0.parse().ok()
}

/// The text before and after the cursor.
fn texts(field: &TextPayload) -> (&str, &str) {
    field
        .document
        .as_ref()
        .map_or(("", ""), |d| (d.before.as_str(), d.after.as_str()))
}

/// Adds one line per value of a keyed archive to `out`, with its key path from `$top`.
fn archive_paths(archive: &bplist::Value<'_>, path: &str, out: &mut Vec<String>) {
    let objects = archive.get("$objects").and_then(bplist::Value::as_array);
    if let (Some(objects), Some(top)) = (objects, archive.get("$top")) {
        object_paths(objects, top, path, 0, out);
    }
}

/// Adds the lines of one value. A UID is followed into `objects`. A data value that is a keyed
/// archive is read the same way.
fn object_paths(
    objects: &[bplist::Value<'_>],
    value: &bplist::Value<'_>,
    path: &str,
    depth: usize,
    out: &mut Vec<String>,
) {
    use bplist::Value as P;
    // A chain of UIDs that does not end stops here.
    if depth > 16 {
        out.push(format!("{path} = (too deep)"));
        return;
    }
    let Some(value) = bplist::resolve(objects, value) else {
        out.push(format!("{path} = $null"));
        return;
    };
    match value {
        P::Dict(pairs) => {
            for (key, child) in pairs {
                if key == "$class" {
                    let name = bplist::resolve(objects, child)
                        .and_then(|class| class.get("$classname"))
                        .and_then(P::as_str)
                        .unwrap_or("?");
                    out.push(format!("{path}.$class = {name}"));
                } else {
                    object_paths(objects, child, &format!("{path}.{key}"), depth + 1, out);
                }
            }
        }
        P::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                object_paths(objects, child, &format!("{path}[{i}]"), depth + 1, out);
            }
        }
        P::Data(bytes) => {
            out.push(format!(
                "{path} = data, {} bytes, starts {}",
                bytes.len(),
                head(bytes)
            ));
            if let Ok(inner) = bplist::decode(bytes) {
                archive_paths(&inner, &format!("{path}<archive>"), out);
            }
        }
        P::String(text) if text.len() > MAX_TEXT => {
            let start: String = text.chars().take(64).collect();
            out.push(format!(
                "{path} = text, {} bytes, starts {start:?}",
                text.len()
            ));
        }
        P::String(text) => out.push(format!("{path} = text {text:?}")),
        other => out.push(format!("{path} = {other:?}")),
    }
}

/// Lengths of a text in several units.
#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    /// Rough count of grapheme clusters: see [`graphemes`].
    graphemes: i64,
    /// Unicode scalar values (Rust `char`).
    scalars: i64,
    utf16: i64,
    utf8: i64,
}

impl Counts {
    fn of(text: &str) -> Self {
        Self {
            graphemes: graphemes(text),
            scalars: text.chars().count() as i64,
            utf16: text.encode_utf16().count() as i64,
            utf8: text.len() as i64,
        }
    }

    fn text(self) -> String {
        format!(
            "{} grapheme clusters (rough count), {} Unicode scalar values (Rust chars), {} UTF-16 \
             code units, {} UTF-8 bytes",
            self.graphemes, self.scalars, self.utf16, self.utf8
        )
    }
}

/// A rough count of grapheme clusters: combining marks, variation selectors, a zero width
/// joiner and the scalar after it, and the second regional indicator of a pair do not start a
/// new cluster. Enough for the texts of step 3.
fn graphemes(text: &str) -> i64 {
    let mut count = 0;
    let (mut after_zwj, mut open_flag) = (false, false);
    for c in text.chars() {
        let u = c as u32;
        let combining = matches!(
            u,
            0x300..=0x36F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F
        ) || matches!(u, 0xFE00..=0xFE0F);
        let regional = matches!(u, 0x1F1E6..=0x1F1FF);
        if u == 0x200D {
            after_zwj = true;
            continue;
        }
        if combining || after_zwj || (regional && open_flag) {
            after_zwj = false;
            open_flag = false;
            continue;
        }
        count += 1;
        open_flag = regional;
    }
    count
}

struct Probe {
    addr: SocketAddr,
    credentials: Credentials,
    file: File,
    /// Received messages from the trace lines of the library. Taken out while
    /// [`Probe::record`] runs.
    tap: Option<mpsc::UnboundedReceiver<Received>>,
    /// Ids of the device events of the current step, in order.
    seen: Vec<String>,
    /// The session UUID of the last text data that the device sent.
    uuid: Option<Vec<u8>>,
    /// High half of `sourceRevision`.
    epoch: u32,
    /// Low half of the last `sourceRevision`.
    revision: u32,
    /// Device `_tiC` events with text data in the current step, and how many of them had all
    /// three parts.
    tic: (u32, u32),
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        let line = format!("{}  {text}", stamp());
        println!("{line}");
        let _ = writeln!(self.file, "{line}");
    }

    /// Writes text to the results file only.
    fn file_only(&mut self, text: &str) {
        let _ = self.file.write_all(text.as_bytes());
    }

    /// Connects. Received messages of earlier steps are dropped first.
    async fn connect(&mut self, timeout: Duration) -> Res<Client> {
        if let Some(tap) = &mut self.tap {
            while tap.try_recv().is_ok() {}
        }
        self.seen.clear();
        self.uuid = None;
        self.tic = (0, 0);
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

    /// Sends one request and logs the request and the decoded answer. Returns the answer
    /// payload.
    async fn send<M: Outgoing + Sync>(&mut self, client: &Client, msg: &M) -> Option<Vec<u8>> {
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

    /// Logs one received message of the tap. Device events go to the screen and the results
    /// file. The decoded text data goes to the results file only.
    fn received(&mut self, rx: Received) {
        let id = rx.id.as_deref().unwrap_or("(no id)");
        let Some(content) = rx.content else {
            self.line(&format!("<- device event `{id}` (received at {})", rx.time));
            self.seen.push(id.to_owned());
            return;
        };
        let mut text = String::new();
        let mut session = None;
        let mut payload = None;
        let version = version_in(&content);
        let _ = writeln!(
            text,
            "  content of {} `{id}` (received at {}): {}",
            rx.kind,
            rx.time,
            short_debug(&content)
        );
        for (at, bytes) in data_blobs(&content) {
            let is_tid = content[..at].ends_with("Str(\"_tiD\"), ");
            if is_tid && session.is_none() {
                session = session_of(&bytes);
                payload = payload_of(&bytes, version);
            }
            match bplist::decode(&bytes) {
                Ok(archive) => {
                    text.push_str("  data as plist: ");
                    plist_dump(&archive, 2, &mut text);
                    let mut paths = Vec::new();
                    archive_paths(&archive, "$top", &mut paths);
                    text.push_str("  data by key path:\n");
                    for path in &paths {
                        let _ = writeln!(text, "    {path}");
                    }
                }
                Err(err) => {
                    let _ = writeln!(text, "  data of {} bytes, not a plist: {err}", bytes.len());
                }
            }
        }
        self.file_only(&text);
        match session {
            Some(session) => {
                self.line(&format!(
                    "   text data in {} `{id}`: session uuid {} bytes, text before the cursor: \
                     {} (decoded content in the results file)",
                    rx.kind,
                    session.uuid.len(),
                    Counts::of(&session.text).text()
                ));
                self.uuid = Some(session.uuid);
            }
            None => self.line(&format!(
                "   content of {} `{id}` in the results file (no text session read)",
                rx.kind
            )),
        }
        if let Some(payload) = payload {
            let all = self.payload_lines(&format!("{} `{id}`", rx.kind), &payload);
            if rx.kind.contains("Event") && id == "_tiC" {
                self.tic.0 += 1;
                self.tic.1 += u32::from(all);
            }
        }
    }

    /// Logs what the library reader gives for text data: its `Debug` form and which parts are
    /// there. The two texts go to the results file only. Returns true if all three parts are
    /// there.
    fn payload_lines(&mut self, what: &str, payload: &TextPayload) -> bool {
        let parts = [
            payload.uuid.is_some(),
            payload.document.is_some(),
            payload.traits.is_some(),
        ];
        let all = parts == [true; 3];
        self.line(&format!("   payload of {what}: {payload:?}"));
        self.line(&format!(
            "   parts of {what}: sessionUUID {}, documentState {}, documentTraits {}; all three: \
             {all}",
            parts[0], parts[1], parts[2]
        ));
        let (before, after) = texts(payload);
        self.file_only(&format!(
            "  text before the cursor {before:?}, after the cursor {after:?}\n"
        ));
        all
    }

    /// Logs every parsed event, every change of the now playing value and every device event
    /// of the tap for `time`. With a time of 0 it logs what is queued.
    async fn record(
        &mut self,
        client: &Client,
        events: &mut broadcast::Receiver<Event>,
        playing: &mut watch::Receiver<NowPlaying>,
        time: Duration,
    ) {
        if !time.is_zero() {
            self.line(&format!("recording events for {time:?}"));
        }
        let mut tap = self.tap.take().expect("tap is in place");
        let end = tokio::time::Instant::now() + time;
        let (mut events_open, mut playing_open, mut tap_open) = (true, true, true);
        loop {
            tokio::select! {
                biased;
                result = tap.recv(), if tap_open => match result {
                    Some(rx) => self.received(rx),
                    None => tap_open = false,
                },
                result = events.recv(), if events_open => match result {
                    Ok(event) => self.line(&format!("<- parsed event {event:?}")),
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
                () = tokio::time::sleep_until(end) => break,
            }
        }
        self.tap = Some(tap);
        self.check_closed(client).await;
    }

    /// Logs how many of each text event came in this step.
    fn text_summary(&mut self) {
        for name in TEXT_EVENTS {
            let n = self.seen.iter().filter(|id| *id == name).count();
            self.line(&format!("in this step: {n} `{name}` events"));
        }
    }

    /// Sends one `_tiC` with the text operation and logs it.
    async fn edit(
        &mut self,
        client: &Client,
        uuid: &[u8],
        name: &str,
        deletion: u32,
        insertion: &str,
    ) {
        let Ok(uuid) = <&[u8; 16]>::try_from(uuid) else {
            self.line("the session uuid does not have 16 bytes: no edit sent");
            return;
        };
        self.revision += 1;
        let revision = (u64::from(self.epoch) << 32 | u64::from(self.revision)).cast_signed();
        self.line(&format!(
            "edit: {name} (deletionCount {deletion}, insertionText {} UTF-16 code units, \
             sourceRevision {revision})",
            insertion.encode_utf16().count()
        ));
        let edit = TextEdit {
            delete: deletion,
            insert: insertion,
            revision,
        };
        let data = text_input::edit_text(uuid, &edit);
        self.event(client, &TextInputCommand { data: &data }).await;
    }

    /// Sends `_tiStart` and reads the text session of its answer. The text goes to the
    /// results file.
    async fn text_start(&mut self, client: &Client) -> Option<TextSession> {
        let payload = self.send(client, &TextInputStart).await?;
        let msg = Message::decode(&payload).ok()?;
        match text_session(&msg) {
            Ok(Some(session)) => {
                self.line(&format!(
                    "text before the cursor: {}",
                    Counts::of(&session.text).text()
                ));
                self.file_only(&format!(
                    "  text {:?}, scalars {}\n",
                    session.text,
                    session.text.escape_unicode()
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
    async fn text_read(&mut self, client: &Client) -> Option<TextSession> {
        if let Some(session) = self.text_start(client).await {
            return Some(session);
        }
        self.line("repeated `_tiStart` gave no session: `_tiStop`, then `_tiStart`");
        self.send(client, &TextInputStop).await;
        self.text_start(client).await
    }

    /// Steps 1 and 2: text events after an `_interest` for the three text events. The connect
    /// sends the only `_tiStart`; its answer gives the session uuid for the edit.
    async fn text_events(&mut self, one_event: bool, typing: Duration, focus: bool) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.record(&client, &mut events, &mut playing, Duration::ZERO)
            .await;
        if one_event {
            let interest = Interest {
                register: &TEXT_EVENTS,
                deregister: &[],
            };
            self.event(&client, &interest).await;
        } else {
            for name in TEXT_EVENTS {
                let interest = Interest {
                    register: &[name],
                    deregister: &[],
                };
                self.event(&client, &interest).await;
            }
        }
        println!();
        println!(
            "Now type two letters on the on-screen keyboard with the Siri Remote, within {} s.",
            typing.as_secs()
        );
        self.line("the owner types two letters");
        self.record(&client, &mut events, &mut playing, typing)
            .await;
        match self.uuid.clone() {
            Some(uuid) => {
                self.edit(&client, &uuid, "insert \"x\"", 0, "x").await;
            }
            None => {
                self.line("no session uuid from the `_tiStart` answer of the connect: no edit sent")
            }
        }
        self.record(&client, &mut events, &mut playing, Duration::from_secs(3))
            .await;
        if focus {
            ask(
                "Press Enter, then within 15 s move the focus away from the text field with the \
                 Siri Remote, and back to it.",
            )
            .await;
            self.line("the owner moves the focus away from the field and back");
            self.record(&client, &mut events, &mut playing, Duration::from_secs(15))
                .await;
        }
        self.text_summary();
        client.close().await?;
        Ok(())
    }

    /// Step 3: which unit `deletionCount` counts in, and whether the device clamps it.
    async fn delete_unit(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.record(&client, &mut events, &mut playing, Duration::ZERO)
            .await;
        let wait = Duration::from_secs(2);
        let Some(mut session) = self.text_read(&client).await else {
            self.line("no text session: no edit sent");
            client.close().await?;
            return Ok(());
        };
        if !session.text.is_empty() {
            let n = session.text.encode_utf16().count() as u32;
            self.line("the field is not empty: the probe clears it");
            let uuid = session.uuid.clone();
            self.edit(
                &client,
                &uuid,
                "clear (its length in UTF-16 code units)",
                n,
                "",
            )
            .await;
            self.record(&client, &mut events, &mut playing, wait).await;
            match self.text_read(&client).await {
                Some(new) => session = new,
                None => self.line("no text session after the clear"),
            }
            if !session.text.is_empty() {
                self.line("the field is still not empty: the counts below start from its text");
            }
        }
        let edits = [
            (
                "insert \"e\" and U+0301 (combining acute accent)",
                0,
                "e\u{301}",
            ),
            ("delete 1 after e + U+0301", 1, ""),
            ("insert the flag U+1F1F8 U+1F1EA", 0, "\u{1F1F8}\u{1F1EA}"),
            ("delete 1 after the flag", 1, ""),
            ("insert \"ab\"", 0, "ab"),
            ("delete 10 (more than the text)", 10, ""),
        ];
        for (name, deletion, insertion) in edits {
            let before = Counts::of(&session.text);
            let uuid = session.uuid.clone();
            self.edit(&client, &uuid, name, deletion, insertion).await;
            self.record(&client, &mut events, &mut playing, wait).await;
            let Some(new) = self.text_read(&client).await else {
                self.line("no text session after the edit: counts not known");
                continue;
            };
            let after = Counts::of(&new.text);
            self.line(&format!(
                "change by \"{name}\": {} grapheme clusters (rough count), {} Unicode scalar \
                 values, {} UTF-16 code units, {} UTF-8 bytes (negative = removed)",
                after.graphemes - before.graphemes,
                after.scalars - before.scalars,
                after.utf16 - before.utf16,
                after.utf8 - before.utf8
            ));
            session = new;
        }
        client.close().await?;
        Ok(())
    }

    /// Step 4: `ToggleCaptions` with the other state, 15 s, then with the first state.
    async fn captions(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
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
        for enabled in [first, !first] {
            let text = if enabled { "YES" } else { "NO" };
            let before = playing.borrow().captions_enabled;
            let seen = ask(&format!(
                "The events say captions {before:?}. Are subtitles visible on the screen now? \
                 Type yes or no and press Enter; the probe then sends \"{text}\"."
            ))
            .await;
            self.line(&format!(
                "before \"{text}\": events say {before:?}, screen visible: {seen}"
            ));
            println!();
            println!(
                "Watch the subtitles for the next 15 s. Note each change and about when it came."
            );
            let toggle = ToggleCaptions(dict(&[("CaptionsEnabled", Value::Str(text.into()))]));
            self.send(&client, &toggle).await;
            self.record(&client, &mut events, &mut playing, Duration::from_secs(15))
                .await;
            let state = playing.borrow().captions_enabled;
            self.line(&format!("caption state after \"{text}\": {state:?}"));
            let note = ask(&format!(
                "What did the screen show during those 15 s after \"{text}\"? Were subtitles \
                 visible all the time, never, or did they change? Type it and press Enter."
            ))
            .await;
            self.line(&format!("screen after \"{text}\": {note}"));
        }
        client.close().await?;
        Ok(())
    }

    /// Step 5: code 19 held for 2 s.
    async fn hold_19(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.record(&client, &mut events, &mut playing, Duration::ZERO)
            .await;
        self.send(&client, &hid(CODE_19, 1)).await;
        self.record(&client, &mut events, &mut playing, Duration::from_secs(2))
            .await;
        self.send(&client, &hid(CODE_19, 2)).await;
        self.record(&client, &mut events, &mut playing, Duration::from_secs(5))
            .await;
        client.close().await?;
        Ok(())
    }

    /// Step 7: a press of code 19 while the device sleeps. Wakes the device with `turn_on`
    /// if the press did not.
    async fn sleep_19(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        self.record(&client, &mut events, &mut playing, Duration::ZERO)
            .await;
        self.line("-> turn_off (the library sends the Sleep key)");
        if let Err(err) = client.turn_off().await {
            self.line(&format!("<- error: {err} ({err:?})"));
        }
        self.record(&client, &mut events, &mut playing, Duration::from_secs(10))
            .await;
        self.line(&format!(
            "power state after 10 s: {:?}",
            client.last_power_state()
        ));
        self.send(&client, &hid(CODE_19, 1)).await;
        self.send(&client, &hid(CODE_19, 2)).await;
        self.record(&client, &mut events, &mut playing, Duration::from_secs(5))
            .await;
        self.line(&format!(
            "power state after the press: {:?}",
            client.last_power_state()
        ));
        let woke = ask(
            "Did the TV wake after the code 19 press? Type y and press Enter if it woke. Type n \
             and press Enter if it did not: the probe then wakes it with turn_on.",
        )
        .await;
        self.line(&format!("TV woke: {woke}"));
        if !woke.eq_ignore_ascii_case("y") {
            let wake = if client.is_connected() {
                client.clone()
            } else {
                self.line("the connection is closed: the probe connects again for turn_on");
                self.connect(SHORT).await?
            };
            self.line("-> turn_on (the library sends the Wake key), to wake the TV");
            match wake.turn_on().await {
                Ok(()) => self.line("<- turn_on sent; the TV should wake within a few seconds"),
                Err(err) => self.line(&format!("<- error: {err} ({err:?})")),
            }
            wake.close().await?;
        }
        client.close().await?;
        Ok(())
    }

    /// Step 6: the app request at the end of the list. Logs only counts, sizes and errors, no
    /// app names or bundle ids.
    async fn app_end(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let mut total = None;
        let mut pages = vec![(0, 1)];
        while let Some((start, count)) = pages.pop() {
            let msg = FetchPage { start, count };
            self.line(&format!(
                "-> request FetchLaunchableApplicationsEvent start {start} count {count} with images"
            ));
            let begin = Instant::now();
            let result = client.request(&msg).await;
            let elapsed = begin.elapsed();
            match result {
                Ok(bytes) => {
                    let value = opack::decode(&bytes)?;
                    let content = value.get("_c");
                    let infos = content.and_then(|c| c.get("AppInfos"));
                    let entries = infos.and_then(Value::as_dict).map(<[_]>::len);
                    let count_key = content
                        .and_then(|c| c.get("AppCountKey"))
                        .and_then(Value::as_i64);
                    self.line(&format!(
                        "<- {} bytes after {elapsed:?}: `AppInfos` present {}, entries {entries:?}, \
                         `AppCountKey` {count_key:?}",
                        bytes.len(),
                        infos.is_some()
                    ));
                    if total.is_none()
                        && let Some(n) = count_key
                    {
                        total = Some(n);
                        // Popped last first: index `n`, then the range `n - 1`, count 2.
                        pages.push((n - 1, 2));
                        pages.push((n, 1));
                    }
                }
                Err(err) => {
                    self.line(&format!("<- error after {elapsed:?}: {err} ({err:?})"));
                    self.check_closed(&client).await;
                }
            }
        }
        client.close().await?;
        Ok(())
    }

    /// Sends one `_interest` event for each text event name.
    async fn register(&mut self, client: &Client) {
        for name in TEXT_EVENTS {
            let interest = Interest {
                register: &[name],
                deregister: &[],
            };
            self.event(client, &interest).await;
        }
    }

    /// Sends `_tiStart` and logs its answer: the whole `_tiD` archive and its key paths go to
    /// the results file, with what the library reader gives. Returns the text data and the key
    /// paths.
    async fn start_full(
        &mut self,
        client: &Client,
        what: &str,
    ) -> Option<(TextPayload, Vec<String>)> {
        self.line(&format!("read with `_tiStart`: {what}"));
        let bytes = self.send(client, &TextInputStart).await?;
        let msg = Message::decode(&bytes).ok()?;
        let mut text = String::new();
        let mut paths = Vec::new();
        match msg
            .field("_tiD")
            .and_then(Value::as_bytes)
            .map(bplist::decode)
        {
            Some(Ok(archive)) => {
                text.push_str("  `_tiD` as plist: ");
                plist_dump(&archive, 2, &mut text);
                archive_paths(&archive, "$top", &mut paths);
                text.push_str("  `_tiD` by key path:\n");
                for path in &paths {
                    let _ = writeln!(text, "    {path}");
                }
            }
            Some(Err(err)) => {
                let _ = writeln!(text, "  `_tiD` is not a plist: {err}");
            }
            None => {}
        }
        self.file_only(&text);
        match text_input::payload(&msg) {
            Ok(Some(payload)) => {
                self.payload_lines(what, &payload);
                Some((payload, paths))
            }
            Ok(None) => {
                self.line("no `_tiD` in the answer");
                None
            }
            Err(err) => {
                self.line(&format!("text data not read: {err}"));
                None
            }
        }
    }

    /// Reads the field with `_tiStart` and logs the text before and after the cursor.
    async fn read_field(&mut self, client: &Client, what: &str) -> Option<TextPayload> {
        let (field, _) = self.start_full(client, what).await?;
        let (before, after) = texts(&field);
        self.line(&format!(
            "RESULT {what}: text before the cursor {before:?}, after the cursor {after:?}"
        ));
        Some(field)
    }

    /// Records for `time` and logs how many of each text event the device sent in that time
    /// and while the probe waited for Enter before it.
    async fn record_text(
        &mut self,
        client: &Client,
        events: &mut broadcast::Receiver<Event>,
        playing: &mut watch::Receiver<NowPlaying>,
        time: Duration,
        what: &str,
    ) {
        let from = self.seen.len();
        self.record(client, events, playing, time).await;
        let [started, stopped, changed] =
            TEXT_EVENTS.map(|name| self.seen[from..].iter().filter(|id| *id == name).count());
        self.line(&format!(
            "RESULT {what}: the device sent {changed} `_tiC`, {started} `_tiStarted`, {stopped} \
             `_tiStopped`"
        ));
    }

    /// Sends one edit to the session of `field`, records for 3 s and reads the field again.
    #[allow(clippy::too_many_arguments)]
    async fn edit_and_read(
        &mut self,
        client: &Client,
        events: &mut broadcast::Receiver<Event>,
        playing: &mut watch::Receiver<NowPlaying>,
        field: &mut TextPayload,
        what: &str,
        deletion: u32,
        insertion: &str,
    ) {
        match field.uuid {
            Some(uuid) => self.edit(client, &uuid, what, deletion, insertion).await,
            None => self.line("no session uuid in the last read: no edit sent"),
        }
        self.record_text(client, events, playing, Duration::from_secs(3), what)
            .await;
        match self.read_field(client, what).await {
            Some(new) => *field = new,
            None => self.line("no text data in the read: the last read is kept"),
        }
    }

    /// Step 8: the text data of a password field, the text events while the owner types and
    /// moves the cursor, and the text data of a normal field to compare the traits.
    async fn password_field(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        let short = Duration::from_secs(1);
        self.record(&client, &mut events, &mut playing, Duration::ZERO)
            .await;
        self.register(&client).await;
        let password = self
            .start_full(&client, "8 password field, first `_tiStart`")
            .await;

        ask(
            "Type two characters of dummy text into the password field on the Apple TV, with \
             the Siri Remote or the on-screen keyboard. Press Enter when you are done.",
        )
        .await;
        self.line("the owner typed two characters on the Apple TV");
        self.record_text(&client, &mut events, &mut playing, short, "8 typing")
            .await;
        let note = ask(
            "What did the password field show while you typed (dots, letters)? Type it and \
             press Enter.",
        )
        .await;
        self.line(&format!("field while typing: {note}"));

        ask(
            "Move the cursor one place to the left in the password field on the Apple TV. Press \
             Enter when you are done, also when the cursor cannot be moved.",
        )
        .await;
        self.line("the owner moved the cursor one place to the left on the Apple TV");
        self.record_text(&client, &mut events, &mut playing, short, "8 cursor move")
            .await;
        let moved =
            ask("Could the cursor be moved at all in this field? Type yes or no and press Enter.")
                .await;
        self.line(&format!(
            "RESULT 8: the cursor could be moved in the password field: {moved}"
        ));
        self.start_full(
            &client,
            "8 password field, second `_tiStart` with no `_tiStop` before it",
        )
        .await;

        ask(
            "Move the focus on the Apple TV to a normal text field that is not a password \
             field, for example a search field. Press Enter when it has the focus.",
        )
        .await;
        self.line("the owner moved the focus to a normal text field");
        self.record_text(&client, &mut events, &mut playing, short, "8 focus change")
            .await;
        let normal = self.start_full(&client, "8 normal field").await;

        let (tic, full) = self.tic;
        self.line(&format!(
            "RESULT 8: `_tiC` events of the device with text data: {tic}; with all three parts: \
             {full}"
        ));
        match (password, normal) {
            (Some((_, password)), Some((_, normal))) => {
                self.line(
                    "RESULT 8 secure flag: key paths with a value that only one of the two \
                     fields has (the flag is one of them; the full lists are in the results \
                     file above)",
                );
                for (name, own, other) in [
                    ("password field", &password, &normal),
                    ("normal field", &normal, &password),
                ] {
                    for path in own.iter().filter(|path| !other.contains(path)) {
                        self.line(&format!("RESULT 8   {name}: {path}"));
                    }
                }
                self.line("RESULT 8 secure flag: key paths with \"secure\" in the name");
                for (name, paths) in [("password field", &password), ("normal field", &normal)] {
                    for path in paths
                        .iter()
                        .filter(|path| path.to_ascii_lowercase().contains("secure"))
                    {
                        self.line(&format!("RESULT 8   {name}: {path}"));
                    }
                }
            }
            _ => self.line(
                "RESULT 8 secure flag: no text data for one of the two fields, nothing to \
                 compare",
            ),
        }
        let kind = ask(
            "What kind of field was the password field (app, screen)? Type it and press Enter.",
        )
        .await;
        self.line(&format!("RESULT 8: the password field was: {kind}"));
        client.close().await?;
        Ok(())
    }

    /// Step 9: `deletionCount` with the full length of the text while the cursor is in the
    /// middle, alone and with `insertionText`.
    async fn delete_in_middle(&mut self) -> Res<()> {
        let client = self.connect(SHORT).await?;
        let (mut events, mut playing) = (client.events(), client.now_playing());
        let (ev, pl) = (&mut events, &mut playing);
        let short = Duration::from_secs(1);
        const MOVE: &str = "Move the cursor three places to the left on the Apple TV, so that \
                            it is between \"abc\" and \"def\". Press Enter when you are done.";
        self.record(&client, ev, pl, Duration::ZERO).await;
        self.register(&client).await;
        let Some(mut field) = self.read_field(&client, "9 start").await else {
            self.line("no text data: no edit sent");
            client.close().await?;
            return Ok(());
        };
        let before = texts(&field).0.encode_utf16().count() as u32;
        if before != 0 {
            self.line("the field is not empty: the probe deletes the text before the cursor");
            self.edit_and_read(&client, ev, pl, &mut field, "9 clear", before, "")
                .await;
        }
        if texts(&field) != ("", "") {
            self.line("the field is still not empty: the results below start from its text");
        }

        // a: "abcdef", then the cursor between "abc" and "def".
        self.edit_and_read(
            &client,
            ev,
            pl,
            &mut field,
            "9a insert \"abcdef\"",
            0,
            "abcdef",
        )
        .await;
        ask(MOVE).await;
        self.line("the owner moved the cursor three places to the left on the Apple TV");
        self.record_text(&client, ev, pl, short, "9a cursor move")
            .await;
        if let Some(new) = self.read_field(&client, "9a after the cursor move").await {
            field = new;
        }

        // b: the full length alone.
        ask(
            "Press Enter: the probe then sends `deletionCount` 6 alone. Watch the text field on \
             the Apple TV.",
        )
        .await;
        let what = "9b `deletionCount` 6 alone";
        self.edit_and_read(&client, ev, pl, &mut field, what, 6, "")
            .await;
        let note = ask(
            "What does the text field show now, and where is the cursor? Type it and press Enter.",
        )
        .await;
        self.line(&format!("RESULT 9b: the field shows: {note}"));

        // c: back to "abc|def".
        match texts(&field) {
            ("abc", "def") => self.line("9c: the field is \"abc|def\": nothing to restore"),
            ("", "def") => {
                let what = "9c restore: insert \"abc\"";
                self.edit_and_read(&client, ev, pl, &mut field, what, 0, "abc")
                    .await;
            }
            (before, _) => {
                let before = before.encode_utf16().count() as u32;
                if before != 0 {
                    let what = "9c restore: delete the text before the cursor";
                    self.edit_and_read(&client, ev, pl, &mut field, what, before, "")
                        .await;
                }
                if !texts(&field).1.is_empty() {
                    ask(
                        "The field still has text after the cursor. Clear the field by hand on \
                         the Apple TV. Press Enter when it is empty.",
                    )
                    .await;
                    self.line("the owner cleared the field on the Apple TV");
                    self.record_text(&client, ev, pl, short, "9c clear by hand")
                        .await;
                    if let Some(new) = self.read_field(&client, "9c after the clear").await {
                        field = new;
                    }
                }
                let what = "9c restore: insert \"abcdef\"";
                self.edit_and_read(&client, ev, pl, &mut field, what, 0, "abcdef")
                    .await;
                ask(MOVE).await;
                self.line("the owner moved the cursor three places to the left on the Apple TV");
                self.record_text(&client, ev, pl, short, "9c cursor move")
                    .await;
                if let Some(new) = self.read_field(&client, "9c after the cursor move").await {
                    field = new;
                }
            }
        }
        if texts(&field) != ("abc", "def") {
            self.line("9c: the field is not \"abc|def\": the result of 9d starts from its text");
        }

        // d: the full length with a text.
        ask(
            "Press Enter: the probe then sends `deletionCount` 6 with `insertionText` \"XY\" in \
             one `_tiC`. Watch the text field on the Apple TV.",
        )
        .await;
        let what = "9d `deletionCount` 6 with `insertionText` \"XY\"";
        self.edit_and_read(&client, ev, pl, &mut field, what, 6, "XY")
            .await;
        let note = ask(
            "What does the text field show now, and where is the cursor? Type it and press Enter.",
        )
        .await;
        self.line(&format!("RESULT 9d: the field shows: {note}"));

        // e: delete what is before the cursor.
        let before = texts(&field).0.encode_utf16().count() as u32;
        if before != 0 {
            let what = "9e clean up: delete the text before the cursor";
            self.edit_and_read(&client, ev, pl, &mut field, what, before, "")
                .await;
        }
        self.line("text after the cursor may stay in the field: clear it by hand");
        client.close().await?;
        Ok(())
    }

    async fn run_step(&mut self, n: u32) -> Res<()> {
        match n {
            1 => self.text_events(true, Duration::from_secs(20), true).await,
            2 => {
                self.text_events(false, Duration::from_secs(10), false)
                    .await
            }
            3 => self.delete_unit().await,
            4 => self.captions().await,
            5 => self.hold_19().await,
            6 => self.app_end().await,
            7 => self.sleep_19().await,
            8 => self.password_field().await,
            _ => self.delete_in_middle().await,
        }
    }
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

/// The fields of the now playing value that the probe needs. No title.
fn playing_text(playing: &NowPlaying) -> String {
    format!(
        "state {:?}, rate {:?}, captions_enabled {:?}",
        playing.state, playing.rate, playing.captions_enabled
    )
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
    const SEARCH: &str = "Open a search field (not a password field) and focus it, so the \
                          on-screen keyboard shows. Have the Siri Remote ready.";
    match n {
        1 => (
            "text events: one `_interest` event for `_tiStarted`, `_tiStopped` and `_tiC`, 20 s \
             of typing, an edit (insert \"x\"), then the focus away and back",
            SEARCH,
            "When the probe says so, type two letters with the Siri Remote within 20 s. Then an \
             \"x\" should be added. Then the probe asks you to move the focus away from the \
             field and back within 15 s.",
        ),
        2 => (
            "text events: one `_interest` event per text event name, 10 s of typing, an edit \
             (insert \"x\")",
            SEARCH,
            "When the probe says so, type two letters with the Siri Remote within 10 s. Then an \
             \"x\" should be added.",
        ),
        3 => (
            "delete unit: e + combining accent, delete 1; a flag, delete 1; \"ab\", delete 10",
            "Open a search field (not a password field) and focus it, so the on-screen \
             keyboard shows. It should be empty: clear it with the Siri Remote, or the probe \
             clears it with one delete of its whole length.",
            "Watch the field after each edit: \"é\" is added, then one delete; a flag is added, \
             then one delete; \"ab\" is added, then a delete of 10. Note what each delete \
             removed.",
        ),
        4 => (
            "captions: `ToggleCaptions` with the other state, 15 s, then the first state, 15 s",
            "A video with subtitles in its audio and subtitle menu must be playing. A scene \
             with speech helps.",
            "Watch the subtitles for 15 s after each send. The probe asks what the screen \
             showed after each one.",
        ),
        5 => (
            "key: `_hidC` 19 held for 2 s (the iPhone names it Power)",
            "TV on, Home Screen in front.",
            "Control Center may open, the TV may sleep, or a menu may show. Note what shows and \
             when (during the hold or after the release).",
        ),
        6 => (
            "apps: the app request with count 1 at the index that equals the number of apps, \
             and a range that crosses the end",
            "TV on. Nothing to prepare.",
            "Nothing should change on the screen.",
        ),
        7 => (
            "key: `turn_off`, 10 s, then a press of `_hidC` 19 while the TV sleeps",
            "TV on, Home Screen in front. The probe puts the TV to sleep itself.",
            "The TV should go to sleep. Then watch whether the code 19 press wakes it. If it \
             does not, the probe wakes it with turn_on after your answer.",
        ),
        8 => (
            "password field: the whole `_tiD` of a password field, the text events while you \
             type and move the cursor, a second `_tiStart`, then the `_tiD` of a normal field",
            "Open a PASSWORD field on the Apple TV and focus it, so the on-screen keyboard \
             shows. Type only dummy text into it, never a real password: the results file and \
             the log hold the text. Have the Siri Remote ready.",
            "The probe sends every message itself. It asks you, one action at a time, to type \
             two characters, to move the cursor one place to the left, and to move the focus \
             to a normal text field. Do each action on the Apple TV, then press Enter.",
        ),
        _ => (
            "delete with the cursor in the middle: \"abc|def\", then `deletionCount` 6 alone, \
             and `deletionCount` 6 with `insertionText` \"XY\"",
            "Open a search field (not a password field) and focus it, so the on-screen \
             keyboard shows. It must be empty: clear it with the Siri Remote.",
            "The probe adds \"abcdef\" and asks you to move the cursor three places to the \
             left on the Apple TV. Before each of the two deletes it waits for Enter: watch \
             which text goes away (before the cursor, after it, or both). After each it asks \
             what the field shows.",
        ),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [addr, credentials, results, rest @ ..] = args.as_slice() else {
        return Err(
            "usage: probe2 <ip:port> <credentials file> <results file> [first step]".into(),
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
    let (tx, rx) = mpsc::unbounded_channel();
    let tap = Tap {
        tx,
        last: Mutex::new(None),
    };
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(open(&log)?))
                .with_filter(tracing_subscriber::EnvFilter::from_default_env()),
        )
        .with(
            tap.with_filter(tracing_subscriber::filter::filter_fn(|meta| {
                meta.target().starts_with("ratv::companion")
            })),
        )
        .init();
    // Any value that is not 0 works as the high half of `sourceRevision`.
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos();
    let mut probe = Probe {
        addr: addr.parse()?,
        credentials: credentials::load(credentials)?,
        file: open(results)?,
        tap: Some(rx),
        seen: Vec::new(),
        uuid: None,
        epoch: nanos | 1,
        revision: 0,
        tic: (0, 0),
    };
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86_400;
    let (year, month, day) = civil_date(days as i64);
    probe.line(&format!(
        "probe2, date {year:04}-{month:02}-{day:02}, times in UTC"
    ));
    probe.line(
        "each step connects with the library as it is: the connect sends its start messages \
         (one of them `_tiStart`); the messages of a step come after them",
    );
    probe.line(&format!(
        "library log: {log}; it holds full messages, also the text of the field; this file \
         holds field text too; do not commit them"
    ));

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

/// Year, month and day of a count of days since 1970-01-01.
fn civil_date(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}
