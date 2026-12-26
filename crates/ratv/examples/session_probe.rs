//! Guided device probe for the Companion session as the iPhone remote sends it: the start and
//! close messages, the events, `_sv`, a Siri hold, and a second connection right after a close.
//!
//! ```text
//! cargo run -p ratv --features sensitive-logs --example session_probe -- \
//!     <ip:port> <credentials file> --label <label> [first step]
//! ```
//!
//! The port is the one of the `_companion-link._tcp` service. `--label` names the run and goes
//! into the name and the header of the results file. Run the probe twice with the same steps:
//! once with `_sv` "715.2" and once with a local edit of `_sv` to "170.18" in `SystemInfo::content`
//! (`crates/ratv-companion/src/message.rs`), with labels such as `sv-715.2` and `sv-170.18`.
//! Then compare the summaries of the two results files.
//!
//! Each step says what to prepare and what to watch, waits for Enter, sends its commands and
//! logs each one with its time (UTC). Then it asks what happened and saves the answer. At the
//! end of each step it writes a summary: each message that the library sent, the answer to
//! each request, the events and requests that the device sent, and the parsed events.
//!
//! Results go to `docs/handover-files/session-probe/<label>-<date>T<time>Z.txt`, and the
//! library log (trace, full messages) to the same name with `.log`. Do not commit them. The
//! log holds raw messages; the results file holds no app names and no text other than the test
//! text of step 6. Step 4 makes its Siri audio once with the macOS `say` and `afconvert` tools,
//! in the same folder. `RUST_LOG` sets the filter of the log; the default is `ratv=trace`.

// A test tool: lints that only matter for library code are off.
#![allow(clippy::pedantic, clippy::nursery)]

#[path = "common/caf.rs"]
mod caf;
#[path = "common/credentials.rs"]
mod credentials;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratv::Credentials;
use ratv::companion::{Client, ClientOptions, Event, HidCommand, NowPlaying, SiriOptions};
use tokio::sync::{broadcast, watch};
use tracing_subscriber::Layer as _;
use tracing_subscriber::layer::{Context, SubscriberExt as _};
use tracing_subscriber::util::SubscriberInitExt as _;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 6;
/// The text that step 6 types into the focused text field.
const TEST_TEXT: &str = "ratv probe";
/// The Siri question of step 4, then 4 s of silence, so the device can stop listening during
/// the hold.
const QUESTION: &str = "What's the weather tomorrow? [[slnc 4000]]";
/// The connection stays open this long after the Siri release.
const AFTER_SIRI: Duration = Duration::from_secs(20);

/// The library log lines that the probe reads, by their message.
const WATCHED: [&str; 12] = [
    "request",
    "requests",
    "event",
    "events",
    "close message",
    "response",
    "request failed",
    "request timed out",
    "close request failed",
    "close request timed out",
    "closed before the answer",
    "received",
];

/// One library log line: a message that was sent or received, or the end of a request.
struct Rec {
    at: Instant,
    what: &'static str,
    id: Option<String>,
    /// The Debug text of the message type of a received message, for example `Response`.
    kind: Option<String>,
    xid: Option<u64>,
    /// The second xid of a `requests` or `events` line.
    x2: Option<u64>,
    err: Option<String>,
}

/// Every [`Rec`] of the run, in order.
static RECS: Mutex<Vec<Rec>> = Mutex::new(Vec::new());

fn recs() -> std::sync::MutexGuard<'static, Vec<Rec>> {
    RECS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The value inside `Some(..)`, or the text itself.
fn inner(text: &str) -> &str {
    text.strip_prefix("Some(")
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(text)
}

#[derive(Default)]
struct Fields {
    message: Option<String>,
    id: Option<String>,
    kind: Option<String>,
    xid: Option<u64>,
    x2: Option<u64>,
    err: Option<String>,
}

impl tracing::field::Visit for Fields {
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        match field.name() {
            "xid" | "x1" => self.xid = Some(value),
            "x2" => self.x2 = Some(value),
            _ => {}
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "id" {
            self.id = Some(value.to_owned());
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let text = format!("{value:?}");
        match field.name() {
            "message" => self.message = Some(text),
            "id" if text != "None" => self.id = Some(inner(&text).trim_matches('"').to_owned()),
            "kind" if text != "None" => self.kind = Some(inner(&text).to_owned()),
            "xid" | "x1" => self.xid = inner(&text).parse().ok(),
            "x2" => self.x2 = inner(&text).parse().ok(),
            "err" => self.err = Some(text),
            _ => {}
        }
    }
}

/// A tracing layer that keeps the watched library log lines in [`RECS`].
struct Tap;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Tap {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let mut f = Fields::default();
        event.record(&mut f);
        let Some(what) = WATCHED.iter().find(|w| f.message.as_deref() == Some(**w)) else {
            return;
        };
        // The second `received` line holds the full message and no kind.
        if *what == "received" && f.kind.is_none() {
            return;
        }
        recs().push(Rec {
            at: Instant::now(),
            what,
            id: f.id,
            kind: f.kind,
            xid: f.xid,
            x2: f.x2,
            err: f.err,
        });
    }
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

fn ms(d: Duration) -> u128 {
    d.as_millis()
}

/// The name of an event, without its values.
fn kind_of(event: &Event) -> String {
    let text = format!("{event:?}");
    let end = text.find([' ', '(', '{']).unwrap_or(text.len());
    text[..end].to_owned()
}

struct Probe {
    addr: SocketAddr,
    credentials: Credentials,
    file: File,
    caf: PathBuf,
    /// The connection that step 5 opens after its close, for step 6.
    next: Option<Client>,
    events: Option<broadcast::Receiver<Event>>,
    playing: Option<watch::Receiver<NowPlaying>>,
    /// Parsed events per kind, since the start of the step.
    counts: BTreeMap<String, usize>,
    /// Changes of the now playing value since the start of the step.
    playing_changes: usize,
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        let line = format!("{}  {text}", stamp());
        println!("{line}");
        let _ = writeln!(self.file, "{line}");
    }

    /// Asks a question and writes it and the answer to the results file.
    async fn answer(&mut self, question: &str) -> String {
        let reply = ask(question).await;
        self.line(&format!("Q: {question}"));
        self.line(&format!("A: {reply}"));
        reply
    }

    /// Waits for Enter before an action that the owner must watch.
    async fn before(&mut self, action: &str) {
        ask(&format!("Press Enter to {action}.")).await;
    }

    async fn connect(&mut self) -> Res<Client> {
        self.line("-> connect");
        let start = Instant::now();
        let client = Client::connect(self.addr, &self.credentials, &ClientOptions::default()).await;
        let elapsed = start.elapsed();
        let client = match client {
            Ok(client) => client,
            Err(err) => {
                self.line(&format!(
                    "   connect failed after {} ms: {err}",
                    ms(elapsed)
                ));
                return Err(err.into());
            }
        };
        self.events = Some(client.events());
        self.playing = Some(client.now_playing());
        self.line(&format!(
            "   connected after {} ms; siri_enabled {:?}, power state {:?}, media controls {:?}",
            ms(elapsed),
            client.siri_enabled(),
            client.last_power_state(),
            client.media_controls(),
        ));
        Ok(client)
    }

    /// Logs one parsed event and counts it.
    fn on_event(&mut self, event: &Event) {
        *self.counts.entry(kind_of(event)).or_default() += 1;
        self.line(&format!("<- event {event:?}"));
    }

    /// Logs the parsed events and counts the now playing changes for `time`.
    async fn record(&mut self, time: Duration) {
        self.line(&format!("recording events for {} s", time.as_secs_f32()));
        let (Some(mut events), Some(mut playing)) = (self.events.take(), self.playing.take())
        else {
            tokio::time::sleep(time).await;
            return;
        };
        let end = tokio::time::Instant::now() + time;
        let (mut events_open, mut playing_open) = (true, true);
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(end) => break,
                result = events.recv(), if events_open => match result {
                    Ok(event) => self.on_event(&event),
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
                        // The value can hold app names and titles: not written.
                        playing.borrow_and_update();
                        self.playing_changes += 1;
                        self.line("<- now playing changed");
                    }
                    Err(_) => playing_open = false,
                },
            }
        }
        self.events = Some(events);
        self.playing = Some(playing);
    }

    /// Logs a command, runs it, and logs its result and time.
    async fn cmd<T: std::fmt::Debug>(
        &mut self,
        what: &str,
        f: impl Future<Output = Result<T, ratv::Error>>,
    ) -> Option<T> {
        self.line(&format!("-> {what}"));
        let start = Instant::now();
        let result = f.await;
        let elapsed = ms(start.elapsed());
        match result {
            Ok(value) => {
                self.line(&format!("   {what}: ok {value:?} after {elapsed} ms"));
                Some(value)
            }
            Err(err) => {
                self.line(&format!("   {what}: error {err} after {elapsed} ms"));
                None
            }
        }
    }

    /// Closes the connection and logs the time it took.
    async fn close(&mut self, client: &Client) {
        self.line("-> close");
        let start = Instant::now();
        let result = client.close().await;
        self.line(&format!(
            "   close: {result:?} after {} ms",
            ms(start.elapsed())
        ));
    }

    /// Starts a new part of the summary: returns the index of the next [`Rec`] and clears the
    /// counts.
    fn mark(&mut self) -> usize {
        if let Some(events) = &mut self.events {
            while events.try_recv().is_ok() {}
        }
        self.counts.clear();
        self.playing_changes = 0;
        recs().len()
    }

    /// Writes the summary of the library log lines from index `from` on.
    fn summary(&mut self, title: &str, from: usize) {
        // Parsed events that came after the last wait.
        if let Some(mut events) = self.events.take() {
            while let Ok(event) = events.try_recv() {
                self.on_event(&event);
            }
            self.events = Some(events);
        }
        let mut out = Vec::new();
        {
            let recs = recs();
            let recs = &recs[from.min(recs.len())..];
            let start = recs.first().map_or_else(Instant::now, |r| r.at);
            let at = |r: &Rec| ms(r.at.saturating_duration_since(start));
            out.push(format!("--- summary: {title}"));
            out.push("sent, in order (time from the first line):".to_owned());
            let mut device_events = BTreeMap::<&str, usize>::new();
            let mut device_requests = BTreeMap::<&str, usize>::new();
            for (i, r) in recs.iter().enumerate() {
                let id = r.id.as_deref().unwrap_or("?");
                match r.what {
                    "request" | "requests" | "close message" => {
                        let close = if r.what == "close message" {
                            " (close)"
                        } else {
                            ""
                        };
                        for xid in [r.xid, r.x2].into_iter().flatten() {
                            let state = if id == "_interest" {
                                "event, no answer".to_owned()
                            } else {
                                answer_of(&recs[i + 1..], id, xid, r.what == "close message")
                                    .map_or_else(
                                        || "no answer seen".to_owned(),
                                        |(text, t)| format!("{text} at +{} ms", at(t)),
                                    )
                            };
                            out.push(format!(
                                "  +{:>6} ms  request {id} xid {xid}{close}: {state}",
                                at(r)
                            ));
                        }
                    }
                    "event" | "events" => {
                        for xid in [r.xid, r.x2].into_iter().flatten() {
                            out.push(format!("  +{:>6} ms  event {id} xid {xid}", at(r)));
                        }
                    }
                    "received" => {
                        let kind = r.kind.as_deref().unwrap_or("");
                        if kind == "Event" {
                            *device_events.entry(id).or_default() += 1;
                        } else if kind == "Request" {
                            *device_requests.entry(id).or_default() += 1;
                            out.push(format!("  +{:>6} ms  device request {id}", at(r)));
                        }
                    }
                    _ => {}
                }
            }
            out.push(format!("device events by id: {device_events:?}"));
            out.push(format!("device requests by id: {device_requests:?}"));
            out.push(format!(
                "_siriEndpoint came: {}",
                device_requests.contains_key("_siriEndpoint")
            ));
        }
        out.push(format!("parsed events by kind: {:?}", self.counts));
        out.push(format!("now playing changes: {}", self.playing_changes));
        out.push("---".to_owned());
        for line in out {
            self.line(&line);
        }
    }

    async fn run_step(&mut self, n: u32) -> Res<()> {
        match n {
            1 => self.start().await,
            2 => self.power().await,
            3 => self.same_actions().await,
            4 => self.siri().await,
            5 => self.close_and_connect().await,
            _ => self.second_connection().await,
        }
    }

    /// Step 1: the start messages and the events of the first seconds.
    async fn start(&mut self) -> Res<()> {
        let from = self.mark();
        let client = self.connect().await?;
        self.record(Duration::from_secs(6)).await;
        self.summary("connect and the first 6 s", from);
        self.close(&client).await;
        Ok(())
    }

    /// Step 2: sleep, wake and the screensaver, each sent by the probe.
    async fn power(&mut self) -> Res<()> {
        let from = self.mark();
        let client = self.connect().await?;
        self.record(Duration::from_secs(3)).await;
        self.before("put the Apple TV to sleep (Sleep key); watch the TV")
            .await;
        self.cmd("turn_off (Sleep key)", client.turn_off()).await;
        self.record(Duration::from_secs(10)).await;
        self.answer("Did the Apple TV go to sleep? Type what you saw, then press Enter.")
            .await;
        self.before("wake the Apple TV (Wake key, after the 6 s wait of the library)")
            .await;
        self.cmd("turn_on (Wake key)", client.turn_on()).await;
        self.record(Duration::from_secs(10)).await;
        self.answer("Did the Apple TV wake up? Type what you saw, then press Enter.")
            .await;
        self.before("start the screensaver (Screensaver key)").await;
        self.cmd("press Screensaver", client.press(HidCommand::Screensaver))
            .await;
        self.record(Duration::from_secs(10)).await;
        self.answer("Did the screensaver start? Type what you saw, then press Enter.")
            .await;
        self.before("leave the screensaver (Menu key)").await;
        self.cmd("press Menu", client.press(HidCommand::Menu)).await;
        self.record(Duration::from_secs(5)).await;
        self.answer("Did the screensaver end? Type what you saw, then press Enter.")
            .await;
        self.close(&client).await;
        self.summary("power", from);
        Ok(())
    }

    /// Step 3: a fixed set of actions, the same in each run, to compare the two `_sv` values.
    async fn same_actions(&mut self) -> Res<()> {
        let from = self.mark();
        let client = self.connect().await?;
        self.record(Duration::from_secs(3)).await;
        self.cmd("power_state", client.power_state()).await;
        self.cmd("refresh", client.refresh()).await;
        self.cmd("press Down", client.press(HidCommand::Down)).await;
        tokio::time::sleep(Duration::from_millis(700)).await;
        self.cmd("press Up", client.press(HidCommand::Up)).await;
        self.record(Duration::from_secs(3)).await;
        self.close(&client).await;
        self.summary("fixed actions (compare between the two runs)", from);
        Ok(())
    }

    /// Step 4: a Siri hold on the Home Screen with recorded audio, then Menu.
    async fn siri(&mut self) -> Res<()> {
        let caf = std::fs::read(&self.caf)?;
        let packets = caf::packets(&caf)?;
        let from = self.mark();
        let client = self.connect().await?;
        self.record(Duration::from_secs(2)).await;
        let Some(mut siri) = self
            .cmd(
                "start_siri (click, key down, _siriStart)",
                client.start_siri(&SiriOptions::default()),
            )
            .await
        else {
            self.close(&client).await;
            self.summary("Siri", from);
            return Ok(());
        };
        self.line(&format!(
            "-> sending {} Opus packets of 20 ms (question, then 4 s of silence)",
            packets.len()
        ));
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        let mut sent = 0;
        for packet in &packets {
            tick.tick().await;
            if siri.ended() {
                self.line("   the Siri session ended during the audio");
                break;
            }
            if let Err(err) = siri.send(packet).await {
                self.line(&format!("   audio failed after {sent} packets: {err}"));
                break;
            }
            sent += 1;
        }
        self.line(&format!("   audio sent: {sent} packets"));
        let ended = siri.ended();
        self.cmd("finish (key up, _siriStop)", siri.finish()).await;
        self.line(&format!("   ended before finish: {ended}"));
        let released = Instant::now();
        self.record(Duration::from_secs(12)).await;
        self.answer(
            "What did the TV show and say? Type it, then press Enter. (Expected: Siri answers \
             the weather question.)",
        )
        .await;
        self.before("press Menu to close the Siri layer").await;
        self.cmd("press Menu", client.press(HidCommand::Menu)).await;
        self.record(Duration::from_secs(3)).await;
        self.answer("Is the Siri layer gone? Type y or n, then press Enter.")
            .await;
        let rest = AFTER_SIRI.saturating_sub(released.elapsed());
        if !rest.is_zero() {
            self.record(rest).await;
        }
        self.close(&client).await;
        self.summary("Siri", from);
        Ok(())
    }

    /// Step 5: the close, then a new connection at once. Step 6 uses the new connection.
    async fn close_and_connect(&mut self) -> Res<()> {
        let client = self.connect().await?;
        self.record(Duration::from_secs(3)).await;
        let from = self.mark();
        self.close(&client).await;
        self.summary("close", from);
        let from = self.mark();
        let start = Instant::now();
        let client = self.connect().await?;
        self.line(&format!(
            "   new connection {} ms after the close returned",
            ms(start.elapsed())
        ));
        self.record(Duration::from_secs(3)).await;
        self.summary("connect right after the close", from);
        self.next = Some(client);
        Ok(())
    }

    /// Step 6: keys, touch and text on the connection of step 5.
    async fn second_connection(&mut self) -> Res<()> {
        let from = self.mark();
        let client = match self.next.take() {
            Some(client) if client.is_connected() => {
                self.line("using the connection of step 5");
                client
            }
            _ => self.connect().await?,
        };
        for key in [
            HidCommand::Right,
            HidCommand::Right,
            HidCommand::Left,
            HidCommand::Down,
            HidCommand::Up,
        ] {
            self.cmd(&format!("press {key:?}"), client.press(key)).await;
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
        self.answer(
            "Did the focus move right, right, left, down, up? Type y or n (and what you saw), \
             then press Enter.",
        )
        .await;
        self.before("press Select (opens the item in focus)").await;
        self.cmd("press Select", client.press(HidCommand::Select))
            .await;
        self.record(Duration::from_secs(2)).await;
        self.answer("Did the item in focus open? Type y or n, then press Enter.")
            .await;
        self.before("press Menu (goes back)").await;
        self.cmd("press Menu", client.press(HidCommand::Menu)).await;
        self.record(Duration::from_secs(2)).await;
        self.answer("Did Menu go back? Type y or n, then press Enter.")
            .await;
        self.before("swipe right, then left (touch), then tap (Select)")
            .await;
        self.cmd(
            "swipe from (0.2, 0.5) to (0.8, 0.5) in 400 ms",
            client.swipe((0.2, 0.5), (0.8, 0.5), Duration::from_millis(400)),
        )
        .await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.cmd(
            "swipe from (0.8, 0.5) to (0.2, 0.5) in 400 ms",
            client.swipe((0.8, 0.5), (0.2, 0.5), Duration::from_millis(400)),
        )
        .await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.cmd("tap (Select down and up)", client.tap()).await;
        self.record(Duration::from_secs(1)).await;
        self.answer(
            "Did the focus move right, then left? Type y or n (and what you saw), then press \
             Enter.",
        )
        .await;
        ask(
            "Now open a search field by hand (for example the Search app) and put the focus in \
             the text field, so the on-screen keyboard shows. Make the field empty. Then press \
             Enter.",
        )
        .await;
        self.record(Duration::from_secs(1)).await;
        self.cmd(
            &format!("set_text {TEST_TEXT:?}"),
            client.set_text(TEST_TEXT),
        )
        .await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        self.read_back(&client, TEST_TEXT).await;
        self.answer(&format!(
            "Does the field show \"{TEST_TEXT}\"? Type y or n, then press Enter."
        ))
        .await;
        self.before("clear the text field").await;
        self.cmd("clear_text", client.clear_text()).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.read_back(&client, "").await;
        self.answer("Is the field empty now? Type y or n, then press Enter.")
            .await;
        self.close(&client).await;
        self.summary("keys, touch and text on the new connection", from);
        Ok(())
    }

    /// Reads the text of the field and writes only whether it is `want`.
    async fn read_back(&mut self, client: &Client, want: &str) {
        self.line("-> text (read back)");
        let state = match client.text().await {
            Ok(Some(text)) => format!("text is {want:?}: {}", text == want),
            Ok(None) => "no text field has focus".to_owned(),
            Err(err) => format!("error {err}"),
        };
        self.line(&format!("   text: {state}"));
    }
}

/// The answer to request `id` with `xid` in `recs`: its text and its line. An error line wins
/// over the received answer, which comes before it.
fn answer_of<'a>(recs: &'a [Rec], id: &str, xid: u64, close: bool) -> Option<(String, &'a Rec)> {
    let failed = recs.iter().find_map(|r| {
        let same_xid = r.xid == Some(xid);
        let same_id = close && r.id.as_deref() == Some(id);
        let err = r.err.as_deref().unwrap_or("");
        match r.what {
            "request failed" if same_xid => Some((format!("error {err}"), r)),
            "request timed out" if same_xid => Some(("timed out".to_owned(), r)),
            "close request failed" if same_id => Some((format!("error {err}"), r)),
            "close request timed out" if same_id => Some(("timed out".to_owned(), r)),
            "closed before the answer" if same_id => {
                Some(("closed before the answer".to_owned(), r))
            }
            _ => None,
        }
    });
    let answered = recs.iter().find(|r| {
        r.what == "received" && r.xid == Some(xid) && r.kind.as_deref() == Some("Response")
    });
    match (failed, answered) {
        // An error answer: the time of the answer, the text of the error.
        (Some((text, _)), Some(r)) if text.starts_with("error") => Some((text, r)),
        (Some(failed), _) => Some(failed),
        (None, Some(r)) => Some(("answered".to_owned(), r)),
        (None, None) => None,
    }
}

/// Name, what to prepare and what to watch of step `n`.
const fn step_text(n: u32) -> (&'static str, &'static str, &'static str) {
    match n {
        1 => (
            "Connect: start messages and the first events",
            "Apple TV awake, Home Screen in front.",
            "Nothing on the TV. The summary shows the order of the start messages and the answers.",
        ),
        2 => (
            "Power: sleep, wake, screensaver",
            "Apple TV awake, Home Screen in front. CEC may be off: then the TV screen stays on, \
             watch the Apple TV picture and its light.",
            "The probe asks for Enter before each key, then asks what you saw.",
        ),
        3 => (
            "Fixed actions for the `_sv` compare",
            "Apple TV awake, Home Screen in front.",
            "The focus moves down, then up. Nothing else to do.",
        ),
        4 => (
            "Siri hold on the Home Screen with a recorded weather question",
            "Apple TV awake, Home Screen in front, sound on. The probe holds Siri for about 6 s. \
             The Siri layer can then stay on the screen for some minutes and block navigation; \
             Siri, then Menu twice, removes it.",
            "Whether the Siri layer opens and Siri answers. Then the probe presses Menu.",
        ),
        5 => (
            "Close, then a new connection at once",
            "Apple TV awake, Home Screen in front.",
            "Nothing on the TV. The summary shows each close request and its answer.",
        ),
        _ => (
            "Keys, touch and text on the new connection",
            "Apple TV awake, Home Screen in front, focus on an app in the top row. Later the \
             probe asks you to open a search field.",
            "The focus moves with keys and swipes; the test text shows in the field.",
        ),
    }
}

/// Makes the Siri audio file in `dir` if it is missing.
fn make_audio(dir: &Path) -> Res<PathBuf> {
    let caf = dir.join("weather.caf");
    if caf.exists() {
        return Ok(caf);
    }
    let wav = dir.join("weather.wav");
    let run = |cmd: &mut std::process::Command| -> Res<()> {
        let status = cmd.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{cmd:?} failed: {status}").into())
        }
    };
    run(std::process::Command::new("say")
        .arg("-o")
        .arg(&wav)
        .arg("--data-format=LEI16@16000")
        .arg(QUESTION))?;
    run(std::process::Command::new("afconvert")
        .args(["-f", "caff", "-d", "opus@16000", "-c", "1"])
        .arg(&wav)
        .arg(&caf))?;
    Ok(caf)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let label = match args.iter().position(|a| a == "--label") {
        Some(i) if i + 1 < args.len() => {
            let label = args.remove(i + 1);
            args.remove(i);
            label
        }
        _ => return Err(USAGE.into()),
    };
    let [addr, credentials, rest @ ..] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let first: u32 = rest.first().map_or(Ok(1), |n| n.parse())?;
    let safe: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/handover-files/session-probe");
    std::fs::create_dir_all(&dir)?;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (year, month, day) = civil_date((secs / 86_400) as i64);
    let time = secs % 86_400;
    let name = format!(
        "{safe}-{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        time / 3600,
        time / 60 % 60,
        time % 60
    );
    let results = dir.join(format!("{name}.txt"));
    let log = dir.join(format!("{name}.log"));
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("ratv=trace"));
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(File::create(&log)?))
                .with_filter(filter),
        )
        .with(
            Tap.with_filter(tracing_subscriber::filter::filter_fn(|meta| {
                meta.target().starts_with("ratv::companion")
            })),
        )
        .init();

    let mut probe = Probe {
        addr: addr.parse()?,
        credentials: credentials::load(credentials)?,
        file: File::create(&results)?,
        caf: make_audio(&dir)?,
        next: None,
        events: None,
        playing: None,
        counts: BTreeMap::new(),
        playing_changes: 0,
    };
    probe.line(&format!(
        "session_probe, label {label}, date {year:04}-{month:02}-{day:02}, times in UTC"
    ));
    probe.line(&format!(
        "`_sv` of this build: the probe cannot read it; the label {label:?} names it"
    ));
    probe.line(&format!("results: {}", results.display()));
    probe.line(&format!(
        "library log: {} (full messages; do not commit)",
        log.display()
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
            probe.line(&format!("step failed: {err}"));
        }
        probe
            .answer("Anything else to note for this step? Type it and press Enter (Enter alone = nothing).")
            .await;
    }
    if let Some(client) = probe.next.take() {
        probe.close(&client).await;
    }
    probe.line("done");
    Ok(())
}

const USAGE: &str =
    "usage: session_probe <ip:port> <credentials file> --label <label> [first step]";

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
