//! Guided device probe for the captions toggle: the request `ToggleCaptions` and media control
//! command 13 (set caption setting) with the setting 4 (toggle).
//!
//! ```text
//! cargo run -p ratv --example captions_probe \
//!     --features companion,discovery,sensitive-logs -- <credentials file> <ip> [parts]
//! ```
//!
//! `parts` is a list of part names with commas, for example `b2,d,e`. Without it all parts run:
//!
//! - `a`: "YES" while captions are off.
//! - `b`: "NO" while captions are on.
//! - `b2`: "YES" while captions are on, and "NO" while captions are off.
//! - `d`: command 13 with the setting 4, as `MediaControlCommand` and as `_mcc`.
//! - `e`: `ToggleCaptions` on the Home Screen with nothing playing.
//! - `lib`: the library call `toggle_captions`: two calls with a playing video, one call in each of
//!   up to two other apps, and one call on the Home Screen. Not part of a run without `parts`.
//!
//! Each part says what to prepare and waits for Enter. The probe sends each message itself,
//! waits 15 seconds, and asks what the TV shows. The screen shows only the prompts, one line per
//! message and one result line per part.
//!
//! Results go to `docs/handover-files/captions-probe/results.txt`, and the messages (`tracing`
//! at trace level) to `results.log` in the same folder. Do not commit them.

// A test tool: lints that only matter for library code are off.
#![allow(clippy::pedantic, clippy::nursery)]

#[path = "common/credentials.rs"]
mod credentials;
#[path = "common/host.rs"]
mod host;

use std::fs::File;
use std::io::Write as _;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ratv::companion::opack::Encoder;
use ratv::companion::{Client, Message, Outgoing};
use ratv::discovery::{ScanOptions, scan};
use ratv::{AppleTv, ClientOptions, Endpoints};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const DIR: &str = "docs/handover-files/captions-probe";
/// Time that the events are recorded after each message.
const WINDOW: Duration = Duration::from_secs(15);
/// Time for the now playing event after a message that prepares a part.
const PREPARE_WAIT: Duration = Duration::from_secs(3);
const CAPTIONS_HELP: &str = "Subtitle lines that come and go with the speech count as captions on.";

/// Media control form that the log named last: 0 none, 1 status, 2 legacy.
static FORM: AtomicU8 = AtomicU8::new(0);
/// `_sv` of the `_systemInfo` answer, as the log showed it.
static SOURCE_VERSION: Mutex<Option<String>> = Mutex::new(None);

/// Request `ToggleCaptions` with `CaptionsEnabled` as the given string.
struct ToggleCaptions(&'static str);

impl Outgoing for ToggleCaptions {
    const ID: &str = "ToggleCaptions";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("CaptionsEnabled").str(self.0);
        });
    }
}

/// Media control command 13 with the setting 4, in the status form.
struct ToggleStatus;

impl Outgoing for ToggleStatus {
    const ID: &str = "MediaControlCommand";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(2, |e| {
            e.str("MediaControlCommand").int(13);
            e.str("MediaCaptionSetting").int(4);
        });
    }
}

/// Media control command 13 with the setting 4, in the legacy form.
struct ToggleLegacy;

impl Outgoing for ToggleLegacy {
    const ID: &str = "_mcc";

    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(2, |e| {
            e.str("_mcc").int(13);
            e.str("_mcs").int(4);
        });
    }
}

/// The date and the time of day (UTC) with milliseconds.
fn stamp() -> (String, String) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let (days, secs, ms) = (
        now.as_secs() / 86_400,
        now.as_secs() % 86_400,
        now.subsec_millis(),
    );
    // Days since 1970-01-01 to a date (civil from days).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, (mp + 2) % 12 + 1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        format!("{y:04}-{m:02}-{d:02}"),
        format!(
            "{:02}:{:02}:{:02}.{ms:03}",
            secs / 3600,
            secs / 60 % 60,
            secs % 60
        ),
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

/// Writes a line to the results file only, with the time of day (UTC).
fn detail(file: &Mutex<File>, text: &str) {
    if let Ok(mut file) = file.lock() {
        let _ = writeln!(file, "{}  {text}", stamp().1);
    }
}

/// Log file that also notes the media control form and the `_sv` of a received message.
struct LogFile(File);

impl std::io::Write for LogFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        if text.contains("media control form") {
            if text.contains("form=\"status\"") {
                FORM.store(1, Ordering::Relaxed);
            } else if text.contains("form=\"legacy\"") {
                FORM.store(2, Ordering::Relaxed);
            }
        }
        const KEY: &str = "(Str(\"_sv\"), ";
        if text.contains("received")
            && let Some(at) = text.find(KEY)
            && let Ok(mut version) = SOURCE_VERSION.lock()
            && version.is_none()
        {
            let rest = &text[at + KEY.len()..];
            *version = Some(rest.split("))").next().unwrap_or(rest).to_owned() + ")");
        }
        self.0.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

fn form() -> &'static str {
    match FORM.load(Ordering::Relaxed) {
        1 => "status",
        2 => "legacy",
        _ => "not seen (see results.log, line 'media control form')",
    }
}

fn source_version() -> String {
    SOURCE_VERSION
        .lock()
        .ok()
        .and_then(|version| version.clone())
        .unwrap_or_else(|| "not seen (search results.log for `_sv` in a received line)".to_owned())
}

fn on_off(state: bool) -> &'static str {
    if state { "ON" } else { "OFF" }
}

struct Probe {
    tv: AppleTv,
    file: Arc<Mutex<File>>,
    /// Part and result, in run order.
    summary: Vec<(String, String)>,
}

impl Probe {
    fn detail(&self, text: &str) {
        detail(&self.file, text);
    }

    fn companion(&self) -> &Client {
        self.tv.companion().expect("checked after the connect")
    }

    /// The last `captions_enabled` of the now playing value.
    fn captions(&self) -> Option<bool> {
        self.companion().now_playing().borrow().captions_enabled
    }

    /// Prints and stores the result line of a part.
    fn finish(&mut self, part: &str, result: &str) {
        println!("part {part}: {result}");
        self.detail(&format!("RESULT part {part}: {result}"));
        self.summary.push((part.to_owned(), result.to_owned()));
    }

    /// Sends a request and writes the answer to the results file. Returns true for an answer
    /// without an error.
    async fn send<M: Outgoing + Sync>(&self, msg: &M, name: &str) -> bool {
        let time = stamp().1;
        let result = self.companion().request(msg).await;
        let text = match &result {
            Ok(answer) => match Message::decode(answer) {
                Ok(msg) => format!("Ok, {} bytes, content {:?}", answer.len(), msg.content()),
                Err(err) => format!("Ok, {} bytes, not readable: {err:?}", answer.len()),
            },
            Err(err) => format!("Err({err:?})"),
        };
        println!("  sent {name}");
        if let Ok(mut file) = self.file.lock() {
            let _ = writeln!(file, "{time}  SEND {name}: {text}");
        }
        self.detail(&format!("ANSWER came for {name}"));
        result.is_ok()
    }

    /// Asks whether the screen shows captions. `None` when the answer is not yes or no.
    async fn screen(&self, when: &str) -> Option<bool> {
        let question = format!("Does the TV show captions {when}? {CAPTIONS_HELP}");
        let answer = ask(&format!(
            "{question}\ny + Enter = yes. n + Enter = no. Or type what you saw, then Enter."
        ))
        .await;
        self.detail(&format!("QUESTION: {question}"));
        self.detail(&format!("ANSWER: {answer}"));
        match answer.as_str() {
            "y" | "yes" => Some(true),
            "n" | "no" => Some(false),
            _ => None,
        }
    }

    /// Checks that a video plays: the device reported a caption state. Asks again until it
    /// does. Returns false when the maintainer gives up.
    async fn playing(&self) -> bool {
        loop {
            let item = self.companion().now_playing().borrow().clone();
            self.detail(&format!(
                "PLAYER CHECK: captions_enabled {:?}, state {:?}, app {:?}, title set {}",
                item.captions_enabled,
                item.state,
                item.app,
                item.title.is_some()
            ));
            if item.captions_enabled.is_some() {
                return true;
            }
            let key = ask(
                "The Apple TV reports no caption state. Start a video that has subtitles in a \
                 player app, for example the TV app, and leave it playing in full screen.\n\
                 Enter = check again. s + Enter = give up this part.",
            )
            .await;
            if key == "s" {
                return false;
            }
        }
    }

    /// Brings captions to `need` before a part. Returns false when that did not work.
    async fn prepare(&self, need: bool) -> bool {
        for _ in 0..2 {
            if self.captions() == Some(need) {
                return true;
            }
            let text = if need { "YES" } else { "NO" };
            let key = ask(&format!(
                "This part needs captions {} first. The Apple TV reports captions {:?}.\n\
                 Enter = the probe sends ToggleCaptions \"{text}\" to prepare. h + Enter = you \
                 have set captions {} by hand with the remote of the Apple TV.",
                on_off(need),
                self.captions(),
                on_off(need)
            ))
            .await;
            if key == "h" {
                self.detail(&format!("PREPARE by hand: captions {}", on_off(need)));
            } else {
                self.send(
                    &ToggleCaptions(text),
                    &format!("ToggleCaptions \"{text}\" (prepare)"),
                )
                .await;
            }
            tokio::time::sleep(PREPARE_WAIT).await;
        }
        self.captions() == Some(need)
    }

    /// One send with the window rule: the before check, the send, 15 s, the after check.
    /// `need` is the caption state before the send, if the part needs one. `expected` maps the
    /// state before the send to the state after it, if the part has an expected state.
    async fn window<M: Outgoing + Sync>(
        &mut self,
        part: &str,
        name: &str,
        msg: Option<&M>,
        need: Option<bool>,
        expected: Option<fn(bool) -> bool>,
    ) {
        self.detail(&format!("PART {part} START: {name}"));
        if !self.playing().await {
            self.finish(part, "FAIL (no caption state)");
            return;
        }
        if let Some(need) = need
            && !self.prepare(need).await
        {
            self.finish(part, &format!("STOP (captions are not {})", on_off(need)));
            return;
        }
        let Some(before) = self.captions() else {
            self.finish(part, "FAIL (no caption state)");
            return;
        };
        println!("\nPART {part}: {name}");
        println!("The Apple TV reports captions {}.", on_off(before));
        let screen = self.screen("now").await;
        self.detail(&format!(
            "BEFORE {name}: captions_enabled {before}, screen {screen:?}"
        ));
        if screen != Some(before) {
            self.finish(
                part,
                "STOP (before the send: the screen and the event do not agree)",
            );
            return;
        }
        let key = ask(&format!(
            "Next: the probe sends {name}, then waits 15 seconds.\n\
             Watch: the captions on the TV during the 15 seconds.\n\
             Enter = send it. s + Enter = skip this part."
        ))
        .await;
        if key == "s" {
            self.finish(part, "SKIP");
            return;
        }
        let answered = match msg {
            Some(msg) => self.send(msg, name).await,
            None => self.toggle().await,
        };
        println!("  waiting 15 seconds");
        tokio::time::sleep(WINDOW).await;
        let after = self.captions();
        println!(
            "The Apple TV reports captions {}.",
            after.map_or("unknown", on_off)
        );
        let screen = self.screen("now, at the end of the 15 seconds").await;
        self.detail(&format!(
            "AFTER {name}: answered {answered}, captions_enabled {after:?}, screen {screen:?}"
        ));
        let agree = screen.is_some() && screen == after;
        let state = format!(
            "answered {answered}, before {}, event after {}, screen after {}",
            on_off(before),
            after.map_or("unknown", on_off),
            screen.map_or("unclear", on_off)
        );
        let result = match expected {
            Some(expected) if agree && after == Some(expected(before)) => "PASS",
            Some(_) => "FAIL",
            None if agree => "PASS (noted, no expected state)",
            None => "FAIL (the screen and the event do not agree)",
        };
        self.finish(part, &format!("{result} ({state})"));
    }

    /// Calls `toggle_captions` and writes the result to the results file. Returns true for
    /// `Ok`.
    async fn toggle(&self) -> bool {
        let time = stamp().1;
        let result = self.companion().toggle_captions().await;
        println!("  called toggle_captions: {result:?}");
        if let Ok(mut file) = self.file.lock() {
            let _ = writeln!(file, "{time}  CALL toggle_captions(): {result:?}");
        }
        self.detail("RESULT came for toggle_captions()");
        result.is_ok()
    }

    /// One call of `toggle_captions` in a place without an expected result: says what to do
    /// first, records the caption state, the result and what the TV showed.
    async fn noted(&mut self, part: &str, action: &str) {
        let key = ask(&format!(
            "PART {part}: toggle_captions\nDo this now: {action}\n\
             Enter = it is done, the probe calls toggle_captions and waits 15 seconds. s + Enter \
             = skip this part."
        ))
        .await;
        if key == "s" {
            self.finish(part, "SKIP");
            return;
        }
        // The now playing event of a new app can come a moment later.
        tokio::time::sleep(PREPARE_WAIT).await;
        let (before, app) = {
            let item = self.companion().now_playing().borrow().clone();
            (item.captions_enabled, item.app)
        };
        self.detail(&format!(
            "PART {part} START: captions_enabled {before:?}, app {app:?}"
        ));
        let ok = self.toggle().await;
        println!("  waiting 15 seconds");
        tokio::time::sleep(WINDOW).await;
        let after = self.captions();
        let question = "What did the TV show during the 15 seconds: did captions come, go, or \
                        did nothing change? Type it, then Enter.";
        let saw = ask(question).await;
        self.detail(&format!("QUESTION: {question}"));
        self.detail(&format!("ANSWER: {saw}"));
        self.finish(
            part,
            &format!(
                "RECORDED (app {app:?}, call Ok {ok}, captions_enabled before {before:?}, after \
                 {after:?}, screen: {saw})"
            ),
        );
    }

    /// Part e: `ToggleCaptions` on the Home Screen with nothing playing.
    async fn home(&mut self) {
        let key = ask("PART e: ToggleCaptions on the Home Screen\n\
             Do this now: stop the video and close the player app: press the TV button of the \
             remote two times, move to the player app, then swipe up on the remote until the \
             app is gone. Then go to the Home Screen.\n\
             Enter = it is done, the probe sends the message and waits 15 seconds. s + Enter = \
             skip this part.")
        .await;
        if key == "s" {
            self.finish("e", "SKIP");
            return;
        }
        let before = self.captions();
        // The other state than the reported one; "YES" when no state is known.
        let text = if before == Some(true) { "NO" } else { "YES" };
        self.detail(&format!("PART e START: captions_enabled {before:?}"));
        let name = format!("ToggleCaptions \"{text}\"");
        let answered = self.send(&ToggleCaptions(text), &name).await;
        println!("  waiting 15 seconds");
        tokio::time::sleep(WINDOW).await;
        let after = self.captions();
        let question = "What did the TV show during the 15 seconds? Type it, then Enter.";
        let saw = ask(question).await;
        self.detail(&format!("QUESTION: {question}"));
        self.detail(&format!("ANSWER: {saw}"));
        self.finish(
            "e",
            &format!(
                "RECORDED (sent \"{text}\", answered {answered}, captions_enabled before \
                 {before:?}, after {after:?}, screen: {saw})"
            ),
        );
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let credentials = credentials::load(args.first().ok_or("missing credentials file")?)?;
    let addr = host::mdns_addr(args.get(1).ok_or("missing address")?).ok_or("bad address")?;
    let parts = args.get(2).map_or("a,b,b2,d,e", String::as_str);
    let runs = |part: &str| parts.split(',').any(|name| name.trim() == part);

    std::fs::create_dir_all(DIR)?;
    let dir = std::fs::canonicalize(DIR)?;
    let (results, log) = (dir.join("results.txt"), dir.join("results.log"));
    let open = |path: &std::path::Path| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    };
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(
            "ratv=trace,ratv_companion=trace",
        ))
        .with_ansi(false)
        .with_writer(Mutex::new(LogFile(open(&log)?)))
        .init();
    let file = Arc::new(Mutex::new(open(&results)?));
    detail(
        &file,
        &format!(
            "captions_probe, {}, parts {parts}, sensitive-logs {}",
            stamp().0,
            cfg!(feature = "sensitive-logs")
        ),
    );

    let key = ask("CONNECT\n\
         Prepare: the Apple TV is on. Open a player app, for example the TV app, and start a \
         video that has subtitles and speech. Leave it playing in full screen.\n\
         Enter = connect. s + Enter = stop the probe.")
    .await;
    if key == "s" {
        return Ok(());
    }
    let mut options = ScanOptions::default();
    if addr.is_ipv6() {
        options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
    }
    options.targets = vec![addr];
    let devices = scan(&options).await?;
    let device = devices.first().ok_or("device not found")?;
    // Companion only, so the log file holds only its messages.
    let endpoints = Endpoints::new(Endpoints::from(device).companion, None);
    let tv = AppleTv::connect(&endpoints, &credentials, &ClientOptions::default()).await?;
    let client = tv.companion().ok_or("no Companion connection")?;

    // Logs each now playing value that the device changes, with its time.
    let mut playing = client.now_playing();
    let events = Arc::clone(&file);
    tokio::spawn(async move {
        while playing.changed().await.is_ok() {
            let text = {
                let item = playing.borrow_and_update();
                format!(
                    "NOW PLAYING EVENT: captions_enabled {:?}, state {:?}, app {:?}, title set {}",
                    item.captions_enabled,
                    item.state,
                    item.app,
                    item.title.is_some()
                )
            };
            detail(&events, &text);
        }
    });
    // The now playing event can come a moment after the connect.
    tokio::time::sleep(Duration::from_secs(2)).await;

    let mut probe = Probe {
        tv,
        file,
        summary: Vec::new(),
    };
    let connected = format!(
        "_sv of the device {}, media control form {}, captions_enabled {:?}",
        source_version(),
        form(),
        probe.captions()
    );
    println!("  connected: {connected}");
    probe.detail(&format!("CONNECTED: {connected}"));

    let other: fn(bool) -> bool = |before| !before;
    if runs("a") {
        let msg = ToggleCaptions("YES");
        probe
            .window(
                "a",
                "ToggleCaptions \"YES\" while captions are off",
                Some(&msg),
                Some(false),
                Some(|_| true),
            )
            .await;
    }
    if runs("b") {
        let msg = ToggleCaptions("NO");
        probe
            .window(
                "b",
                "ToggleCaptions \"NO\" while captions are on",
                Some(&msg),
                Some(true),
                Some(|_| false),
            )
            .await;
    }
    if runs("b2") {
        let msg = ToggleCaptions("YES");
        probe
            .window(
                "b2-on",
                "ToggleCaptions \"YES\" while captions are on",
                Some(&msg),
                Some(true),
                None,
            )
            .await;
        let msg = ToggleCaptions("NO");
        probe
            .window(
                "b2-off",
                "ToggleCaptions \"NO\" while captions are off",
                Some(&msg),
                Some(false),
                None,
            )
            .await;
    }
    if runs("d") {
        probe
            .window(
                "d-status",
                "MediaControlCommand 13 with MediaCaptionSetting 4",
                Some(&ToggleStatus),
                None,
                Some(other),
            )
            .await;
        probe
            .window(
                "d-legacy",
                "_mcc 13 with _mcs 4",
                Some(&ToggleLegacy),
                None,
                Some(other),
            )
            .await;
    }
    if runs("e") {
        probe.home().await;
    }
    if runs("lib") {
        let none = None::<&ToggleCaptions>;
        for part in ["lib-1", "lib-2"] {
            probe
                .window(
                    part,
                    "the library call toggle_captions",
                    none,
                    None,
                    Some(other),
                )
                .await;
        }
        for part in ["lib-app-1", "lib-app-2"] {
            probe
                .noted(
                    part,
                    "open another player app (not the TV app), for example HBO Max or Disney+, \
                     and start a video in full screen.",
                )
                .await;
        }
        probe
            .noted(
                "lib-home",
                "stop the video and close the player app: press the TV button of the remote two \
                 times, move to the player app, then swipe up on the remote until the app is \
                 gone. Then go to the Home Screen.",
            )
            .await;
    }

    let time = stamp().1;
    let closed = probe.tv.close().await;
    probe.detail(&format!("CALL close() queued at {time}: {closed:?}"));

    let mut lines = vec!["SUMMARY".to_owned(), format!("  {connected}")];
    for (part, result) in &probe.summary {
        lines.push(format!("  {part:<9} {result}"));
    }
    println!();
    for line in &lines {
        println!("{line}");
        probe.detail(line);
    }
    probe.detail("DONE");

    println!("\nResults: {}", results.display());
    println!("Log:     {}", log.display());
    println!("Give the path of the results file to the assistant");
    Ok(())
}
