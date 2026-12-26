//! Guided device probe for the media control messages: the form of the connection, each
//! media control command, the volume, the flags events and `refresh`.
//!
//! ```text
//! cargo run -p ratv --example media_control_probe \
//!     --features companion,mrp,discovery,sensitive-logs -- <credentials file> <ip>
//! ```
//!
//! The probe runs 6 steps. Each step says what to prepare and what to watch, and waits for
//! Enter (`s` and Enter skips the step). The probe sends each command itself and asks what the
//! TV showed. The screen shows only the prompts, one line per command and one result line per
//! step.
//!
//! Results go to `docs/handover-files/media-control-probe/results.txt`, and the messages
//! (`tracing` at trace level) to `results.log` in the same folder. Do not commit them.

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
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratv::companion::{Client, Event, MediaControl, MediaControlFlags, Message};
use ratv::discovery::{ScanOptions, scan};
use ratv::{AppleTv, ClientOptions, Credentials, Endpoints};
use ratv_companion::message::volume_response;
use tokio::sync::broadcast::error::RecvError;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 6;
const DIR: &str = "docs/handover-files/media-control-probe";
/// Time between a command and the read that checks it.
const SETTLE: Duration = Duration::from_millis(500);
/// Time between an action and the read of its flags events.
const EVENT_WAIT: Duration = Duration::from_secs(3);
/// Time between the begin and the end of a fast forward or a rewind.
const HOLD: Duration = Duration::from_secs(3);
/// Two events with the same flags within this time count as a double event.
const DOUBLE: Duration = Duration::from_millis(100);
const KEYS: &str = "Enter = run the step. s + Enter = skip the step.";

/// Form that the log named last: 0 none, 1 status, 2 legacy.
static FORM: AtomicU8 = AtomicU8::new(0);

/// A flags event: when it came, its time of day (UTC) and its flags.
type Seen = Arc<Mutex<Vec<(Instant, String, u32)>>>;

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

/// Log file that also notes the media control form that the library logs.
struct LogFile(File);

impl std::io::Write for LogFile {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let has = |text: &[u8]| buf.windows(text.len()).any(|part| part == text);
        if has(b"media control form") {
            if has(b"form=\"status\"") {
                FORM.store(1, Ordering::Relaxed);
            } else if has(b"form=\"legacy\"") {
                FORM.store(2, Ordering::Relaxed);
            }
        }
        self.0.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// The form that the log named since the last connect started.
fn form() -> &'static str {
    match FORM.load(Ordering::Relaxed) {
        1 => "status",
        2 => "legacy",
        _ => "not seen (see results.log, line 'media control form')",
    }
}

fn hex(flags: Option<MediaControlFlags>) -> String {
    flags.map_or_else(|| "None".to_owned(), |flags| format!("{:#06x}", flags.0))
}

/// Connects over Companion only, so the log file holds only its messages. Returns the handle
/// and the time that the connect took. Starts a task that logs each event and keeps the flags
/// events in `seen`.
async fn connect(
    endpoints: &Endpoints,
    credentials: &Credentials,
    file: &Arc<Mutex<File>>,
    seen: &Seen,
) -> Res<(AppleTv, Duration)> {
    FORM.store(0, Ordering::Relaxed);
    let time = stamp().1;
    let start = Instant::now();
    let tv = AppleTv::connect(endpoints, credentials, &ClientOptions::default()).await;
    let took = start.elapsed();
    if let Ok(mut file) = file.lock() {
        let _ = writeln!(
            file,
            "{time}  CALL connect: {:?}, took {} ms",
            tv.as_ref().map(|_| ()),
            took.as_millis()
        );
    }
    let tv = tv?;
    let mut events = tv.companion().ok_or("no Companion connection")?.events();
    let (file, seen) = (Arc::clone(file), Arc::clone(seen));
    tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    let time = stamp().1;
                    if let Event::MediaControl(flags) = &event
                        && let Ok(mut seen) = seen.lock()
                    {
                        seen.push((Instant::now(), time, flags.0));
                    }
                    detail(&file, &format!("EVENT {event:?}"));
                }
                Err(RecvError::Lagged(n)) => detail(&file, &format!("EVENT missed {n}")),
                Err(RecvError::Closed) => break,
            }
        }
    });
    Ok((tv, took))
}

struct Probe {
    tv: AppleTv,
    endpoints: Endpoints,
    credentials: Credentials,
    file: Arc<Mutex<File>>,
    seen: Seen,
    /// Step and result, in run order.
    summary: Vec<(u32, String)>,
    /// Commands of step 2 that were sent again as `_mcc`, with what that gave.
    again: Vec<String>,
}

impl Probe {
    fn detail(&self, text: &str) {
        detail(&self.file, text);
    }

    fn companion(&self) -> &Client {
        self.tv.companion().expect("checked after the connect")
    }

    /// Says what the step needs and waits for Enter. Returns false when the step is skipped.
    async fn start(&mut self, step: u32, title: &str, body: &str) -> bool {
        let key = ask(&format!("STEP {step} of {STEPS}: {title}\n{body}\n{KEYS}")).await;
        let skipped = key == "s";
        let state = if skipped { "SKIPPED" } else { "START" };
        self.detail(&format!("STEP {step} {state}: {title}"));
        if skipped {
            self.finish(step, "SKIP");
        }
        !skipped
    }

    /// Prints and stores the result line of a step.
    fn finish(&mut self, step: u32, result: &str) {
        println!("step {step}: {result}");
        self.detail(&format!("RESULT step {step}: {result}"));
        self.summary.push((step, result.to_owned()));
    }

    /// Writes a call with the time before it was sent to the results file, and one short line
    /// to the screen.
    fn sent(&self, time: &str, call: &str, result: &str) {
        println!("  sent {call}");
        if let Ok(mut file) = self.file.lock() {
            let _ = writeln!(file, "{time}  CALL {call}: {result}");
        }
    }

    /// Sends a command in the form of the connection. Returns true when the call succeeded.
    async fn media(&self, command: MediaControl) -> bool {
        let time = stamp().1;
        let result = self.companion().media(command).await;
        self.sent(
            &time,
            &format!("media({command:?})"),
            &format!("{result:?}"),
        );
        result.is_ok()
    }

    /// Sends a command as `_mcc` with an own request. Returns the answer.
    async fn mcc(&self, command: MediaControl) -> Option<bytes::Bytes> {
        let time = stamp().1;
        let result = self.companion().request(&command).await;
        let text = match &result {
            Ok(answer) => format!("Ok, {} bytes", answer.len()),
            Err(err) => format!("Err({err:?})"),
        };
        self.sent(&time, &format!("request(_mcc {command:?})"), &text);
        result.ok()
    }

    /// Reads the volume with `volume()`.
    async fn volume(&self) -> Option<f32> {
        let time = stamp().1;
        let result = self.companion().volume().await;
        self.sent(&time, "volume()", &format!("{result:?}"));
        if let Ok(volume) = &result {
            println!("  volume is {volume:.3}");
        }
        result.ok()
    }

    /// Sets the volume with `set_volume`. Returns true when the call succeeded.
    async fn set_volume(&self, volume: f32) -> bool {
        let time = stamp().1;
        let result = self.companion().set_volume(volume).await;
        self.sent(
            &time,
            &format!("set_volume({volume:.3})"),
            &format!("{result:?}"),
        );
        result.is_ok()
    }

    /// Reads the volume with `_mcc` 5 and an own request.
    async fn mcc_volume(&self) -> Option<f64> {
        let answer = self.mcc(MediaControl::GetVolume).await?;
        let volume = Message::decode(&answer)
            .map_err(|err| format!("{err:?}"))
            .and_then(|msg| volume_response(&msg).map_err(|err| format!("{err:?}")));
        self.detail(&format!("READ volume of the `_mcc` 5 answer: {volume:?}"));
        if let Ok(volume) = &volume {
            println!("  volume is {volume:.3}");
        }
        volume.ok()
    }

    /// Asks a yes or no question, saves the answer and returns true for yes.
    async fn yes(&self, question: &str) -> bool {
        let answer = ask(&format!(
            "{question}\ny + Enter = yes. n + Enter = no. Or type what you saw, then Enter \
             (counts as no)."
        ))
        .await;
        self.detail(&format!("QUESTION: {question}"));
        self.detail(&format!("ANSWER: {answer}"));
        matches!(answer.as_str(), "y" | "yes")
    }

    /// Says what the probe sends next and waits for Enter. Returns false for `s`.
    async fn enter(&self, next: &str, watch: &str) -> bool {
        ask(&format!(
            "Next: the probe sends {next}.\nWatch: {watch}\n\
             Enter = send it. s + Enter = skip this command."
        ))
        .await
            != "s"
    }

    /// Tells the maintainer what to do on the TV and waits for Enter.
    async fn by_hand(&self, action: &str) {
        ask(&format!("Do this now: {action}\nEnter = it is done.")).await;
        self.detail(&format!("MAINTAINER: {action}"));
    }

    /// Checks that the device reports a player: flags that are not zero, or a now playing
    /// item. Asks again until it does. Returns false when the maintainer gives up.
    async fn player(&self) -> bool {
        loop {
            let flags = self.companion().media_controls();
            let item = self.companion().now_playing().borrow().clone();
            self.detail(&format!(
                "PLAYER CHECK: media_controls {}, now playing state {:?}, app {:?}, title set \
                 {}",
                hex(flags),
                item.state,
                item.app,
                item.title.is_some()
            ));
            if flags.is_some_and(|flags| !flags.is_empty())
                || item.state.is_some()
                || item.title.is_some()
            {
                return true;
            }
            let key = ask(
                "The Apple TV reports no player: the flags are 0 and there is no now playing \
                 item. Start a video in a player app.\n\
                 Enter = check again. s + Enter = give up this step.",
            )
            .await;
            if key == "s" {
                return false;
            }
        }
    }

    /// Runs one command of step 2: sends `commands` in the form of the connection, with `gap`
    /// between them, and asks `question`. Without an effect, sends them one time as `_mcc`
    /// and asks again. An empty `question` means that the command shows nothing: the call
    /// result counts. Returns true when the command worked in the form of the connection, and
    /// `None` when it was skipped.
    async fn command(
        &mut self,
        name: &str,
        commands: &[MediaControl],
        gap: Duration,
        watch: &str,
        question: &str,
    ) -> Option<bool> {
        self.detail(&format!("COMMAND {name}"));
        if !self.enter(name, watch).await {
            self.detail(&format!("COMMAND {name}: skipped"));
            return None;
        }
        let mut worked = true;
        for (index, command) in commands.iter().enumerate() {
            if index > 0 {
                tokio::time::sleep(gap).await;
            }
            worked &= self.media(*command).await;
        }
        if worked && !question.is_empty() {
            worked = self.yes(question).await;
        }
        self.detail(&format!(
            "COMMAND {name}, form of the connection: worked {worked}"
        ));
        if worked {
            return Some(true);
        }

        if !self
            .enter(&format!("{name} one more time, as `_mcc`"), watch)
            .await
        {
            self.again.push(format!("{name}: `_mcc` skipped"));
            return Some(false);
        }
        let mut legacy = true;
        for (index, command) in commands.iter().enumerate() {
            if index > 0 {
                tokio::time::sleep(gap).await;
            }
            legacy &= self.mcc(*command).await.is_some();
        }
        if legacy && !question.is_empty() {
            legacy = self.yes(question).await;
        }
        self.detail(&format!("COMMAND {name}, `_mcc`: worked {legacy}"));
        self.again.push(format!(
            "{name}: `_mcc` {}",
            if legacy { "worked" } else { "did not work" }
        ));
        Some(false)
    }

    /// Step 2: each media control command with its effect on the screen.
    async fn commands(&mut self) {
        if !self.player().await {
            self.finish(2, "FAIL (no player)");
            return;
        }
        use MediaControl::*;
        let none = Duration::ZERO;
        let list: [(&str, &[MediaControl], Duration, &str, &str); 9] = [
            (
                "Pause (2)",
                &[Pause],
                none,
                "the video pauses.",
                "Did the video pause?",
            ),
            (
                "Play (1)",
                &[Play],
                none,
                "the video plays again.",
                "Did the video play again?",
            ),
            (
                "SkipBy +10 (7)",
                &[SkipBy(10.0)],
                none,
                "the video jumps about 10 seconds forward.",
                "Did the video jump about 10 seconds forward?",
            ),
            (
                "SkipBy -10 (7)",
                &[SkipBy(-10.0)],
                none,
                "the video jumps about 10 seconds back.",
                "Did the video jump about 10 seconds back?",
            ),
            (
                "FastForwardBegin (8), then FastForwardEnd (9) after 3 seconds",
                &[FastForwardBegin, FastForwardEnd],
                HOLD,
                "the video goes fast forward for about 3 seconds, then plays at normal speed.",
                "Did the video go fast forward and then play at normal speed?",
            ),
            (
                "RewindBegin (10), then RewindEnd (11) after 3 seconds",
                &[RewindBegin, RewindEnd],
                HOLD,
                "the video goes back fast for about 3 seconds, then plays at normal speed.",
                "Did the video go back fast and then play at normal speed?",
            ),
            (
                "NextTrack (3)",
                &[NextTrack],
                none,
                "the next video or episode starts. Skip this command when the video has no \
                 next item.",
                "Did the next video or episode start?",
            ),
            (
                "PreviousTrack (4)",
                &[PreviousTrack],
                none,
                "the video starts from its beginning, or the previous video starts.",
                "Did the video start from its beginning, or did the previous video start?",
            ),
            (
                "GetCaptionSettings (12)",
                &[GetCaptionSettings],
                none,
                "nothing changes on the TV. The probe checks only that the device answers.",
                "",
            ),
        ];
        let (mut failed, mut skipped) = (Vec::new(), Vec::new());
        for (name, commands, gap, watch, question) in list {
            match self.command(name, commands, gap, watch, question).await {
                Some(true) => {}
                Some(false) => failed.push(name),
                None => skipped.push(name),
            }
        }
        let mut result = if failed.is_empty() {
            "PASS".to_owned()
        } else {
            format!("FAIL (no effect or error: {})", failed.join("; "))
        };
        if !skipped.is_empty() {
            result.push_str(&format!(" (skipped: {})", skipped.join("; ")));
        }
        self.finish(2, &result);
    }

    /// Step 3: `volume` and `set_volume`, and `_mcc` 5 and 6 when they fail.
    async fn volumes(&mut self) {
        let first = self.volume().await;
        let mut calls = false;
        let mut answer = String::new();
        if let Some(first) = first {
            // 0.1 away from the read value, down when there is room.
            let target = if first >= 0.1 {
                first - 0.1
            } else {
                first + 0.1
            };
            if self
                .enter(
                    &format!("set_volume({target:.3}); the volume is {first:.3} now"),
                    "the volume of the TV or the receiver (the level on the screen or the \
                     display, or the sound).",
                )
                .await
            {
                let set = self.set_volume(target).await;
                tokio::time::sleep(SETTLE).await;
                let second = self.volume().await;
                let question = "Did the volume of the TV or the receiver change?";
                answer = ask(&format!(
                    "{question}\ny + Enter = yes. n + Enter = no. c + Enter = cannot tell \
                     (this setup cannot change the volume). Or type what you saw, then Enter \
                     (counts as no)."
                ))
                .await;
                self.detail(&format!("QUESTION: {question}"));
                self.detail(&format!("ANSWER: {answer}"));
                let back = self.set_volume(first).await;
                tokio::time::sleep(SETTLE).await;
                let third = self.volume().await;
                let read = second.is_some_and(|second| (second - target).abs() < 0.02);
                let restored = third.is_some_and(|third| (third - first).abs() < 0.02);
                self.detail(&format!(
                    "CHECK set {set}, read after the set near {target:.3}: {read}, set back \
                     {back}, read after the set back near {first:.3}: {restored}"
                ));
                calls = set && read;
            } else {
                self.finish(3, "SKIP");
                return;
            }
        }
        if answer == "c" {
            self.finish(
                3,
                &format!("NO RESULT (cannot tell; calls worked: {calls})"),
            );
            return;
        }
        if calls && matches!(answer.as_str(), "y" | "yes") {
            self.finish(3, "PASS");
            return;
        }

        // The volume calls failed or had no effect: the same with `_mcc` 5 and 6.
        println!("\nThe volume calls failed or had no effect. The probe tries `_mcc` 5 and 6.");
        let Some(first) = self.mcc_volume().await else {
            self.finish(3, "FAIL (volume calls; `_mcc` 5 failed too)");
            return;
        };
        let target = if first >= 0.1 {
            first - 0.1
        } else {
            first + 0.1
        };
        let mut legacy = false;
        if self
            .enter(
                &format!("`_mcc` 6 with the volume {target:.3}; the volume is {first:.3} now"),
                "the volume of the TV or the receiver.",
            )
            .await
        {
            let set = self.mcc(MediaControl::SetVolume(target)).await.is_some();
            tokio::time::sleep(SETTLE).await;
            let second = self.mcc_volume().await;
            let changed = self
                .yes("Did the volume of the TV or the receiver change?")
                .await;
            self.mcc(MediaControl::SetVolume(first)).await;
            let read = second.is_some_and(|second| (second - target).abs() < 0.02);
            self.detail(&format!(
                "CHECK `_mcc` 6 sent {set}, read after it near {target:.3}: {read}"
            ));
            legacy = set && read && changed;
        }
        self.finish(
            3,
            if legacy {
                "FAIL (volume calls; `_mcc` 5 and 6 worked)"
            } else {
                "FAIL (volume calls; `_mcc` 5 answered, `_mcc` 6 had no effect or was skipped)"
            },
        );
    }

    /// Takes the flags events since the last call and writes them to the results file.
    /// Returns their number and whether two of them had the same flags within `DOUBLE`.
    fn take_events(&self, part: &str) -> (usize, bool) {
        let events = self
            .seen
            .lock()
            .map(|mut seen| std::mem::take(&mut *seen))
            .unwrap_or_default();
        for (_, time, flags) in &events {
            self.detail(&format!("FLAGS EVENT in {part}: at {time}, {flags:#06x}"));
        }
        let double = events
            .windows(2)
            .any(|pair| pair[0].2 == pair[1].2 && pair[1].0.duration_since(pair[0].0) < DOUBLE);
        self.detail(&format!(
            "FLAGS in {part}: {} events, double event {double}, media_controls {}",
            events.len(),
            hex(self.companion().media_controls())
        ));
        (events.len(), double)
    }

    /// Step 4: the flags follow the app, with one event per change.
    async fn flags(&mut self) {
        if !self.player().await {
            self.finish(4, "FAIL (no player)");
            return;
        }
        self.take_events("before step 4");
        let mut counts = Vec::new();
        let mut double = false;

        if self.enter("Pause (2)", "the video pauses.").await {
            self.media(MediaControl::Pause).await;
        }
        tokio::time::sleep(EVENT_WAIT).await;
        counts.push(("a pause", self.take_events("4a pause")));

        let by_hand = [
            (
                "b Home Screen",
                "go to the Home Screen with the remote of the Apple TV: press and hold the \
                 Back button (the Menu button on an older remote) until the Home Screen shows.",
            ),
            (
                "c app closed",
                "close the player app: press the TV button of the remote two times, move to \
                 the player app, then swipe up on the remote until the app is gone.",
            ),
            (
                "d player open",
                "open the player app again and start a video. Wait until it plays.",
            ),
        ];
        for (part, action) in by_hand {
            self.by_hand(action).await;
            tokio::time::sleep(EVENT_WAIT).await;
            counts.push((part, self.take_events(&format!("4{part}"))));
        }

        let mut total = 0;
        let mut line = String::new();
        for (part, (count, twice)) in &counts {
            total += count;
            double |= twice;
            line.push_str(&format!("{part}: {count}. "));
        }
        println!("  flags events: {line}");
        let result = match (total > 0, double) {
            (true, false) => "PASS".to_owned(),
            (false, _) => "FAIL (no flags event)".to_owned(),
            (true, true) => "FAIL (two events with the same flags within 100 ms)".to_owned(),
        };
        self.finish(4, &format!("{result} (events: {})", line.trim_end()));
    }

    /// Step 5: `refresh` gives one flags event.
    async fn refresh(&mut self) {
        self.take_events("before step 5");
        let time = stamp().1;
        let start = Instant::now();
        let result = self.companion().refresh().await;
        self.sent(&time, "refresh()", &format!("{result:?}"));
        // Waits up to 5 s for the first event, then 1 s more for a second one.
        while start.elapsed() < Duration::from_secs(5)
            && self.seen.lock().is_ok_and(|seen| seen.is_empty())
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        let (count, _) = self.take_events("5 refresh");
        println!("  flags events after refresh: {count}");
        let result = match (result.is_ok(), count) {
            (true, 1) => "PASS".to_owned(),
            (false, _) => format!("FAIL (refresh failed; {count} flags events)"),
            (true, count) => format!("FAIL ({count} flags events)"),
        };
        self.finish(5, &result);
    }

    /// Step 6: close, connect again, pause and play. Returns the time of the connect.
    async fn again(&mut self) -> Option<Duration> {
        let time = stamp().1;
        let closed = self.tv.close().await;
        self.sent(&time, "close()", &format!("{closed:?}"));
        let connected = connect(&self.endpoints, &self.credentials, &self.file, &self.seen).await;
        let (tv, took) = match connected {
            Ok(connected) => connected,
            Err(err) => {
                self.detail(&format!("CONNECT failed: {err}"));
                self.finish(6, "FAIL (the connect failed)");
                return None;
            }
        };
        self.tv = tv;
        let flags = self.companion().media_controls();
        println!(
            "  connected in {} ms, flags {}, form {}",
            took.as_millis(),
            hex(flags),
            form()
        );
        self.detail(&format!(
            "CONNECT 2: {} ms, media_controls {}, form {}",
            took.as_millis(),
            hex(flags),
            form()
        ));
        if !self.player().await {
            self.finish(6, "FAIL (no player)");
            return Some(took);
        }
        let mut pass = true;
        for (name, command, watch, question) in [
            (
                "Pause (2)",
                MediaControl::Pause,
                "the video pauses.",
                "Did the video pause?",
            ),
            (
                "Play (1)",
                MediaControl::Play,
                "the video plays again.",
                "Did the video play again?",
            ),
        ] {
            if self.enter(name, watch).await {
                pass &= self.media(command).await && self.yes(question).await;
            } else {
                pass = false;
            }
        }
        self.finish(6, if pass { "PASS" } else { "FAIL" });
        Some(took)
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let credentials = credentials::load(args.first().ok_or("missing credentials file")?)?;
    let addr = host::mdns_addr(args.get(1).ok_or("missing address")?).ok_or("bad address")?;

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
    let seen: Seen = Arc::default();
    detail(
        &file,
        &format!(
            "media_control_probe, {}, sensitive-logs {}",
            stamp().0,
            cfg!(feature = "sensitive-logs")
        ),
    );

    // Step 1: the connect, its time, the flags right after it and the form.
    let key = ask(&format!(
        "STEP 1 of {STEPS}: connect\n\
         Prepare: the Apple TV is on. Any screen.\n\
         The step: finds the device, connects, and reads the flags right after the connect.\n\
         Watch: nothing changes on the TV.\n\
         Enter = connect. s + Enter = stop the probe."
    ))
    .await;
    if key == "s" {
        return Ok(());
    }
    detail(&file, "STEP 1 START: connect");
    let mut options = ScanOptions::default();
    if addr.is_ipv6() {
        options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
    }
    options.targets = vec![addr];
    let devices = scan(&options).await?;
    let device = devices.first().ok_or("device not found")?;
    let endpoints = Endpoints::new(Endpoints::from(device).companion, None);
    let (tv, first_connect) = connect(&endpoints, &credentials, &file, &seen).await?;
    let flags = tv.companion().and_then(Client::media_controls);
    let first_form = form();
    let mut probe = Probe {
        tv,
        endpoints,
        credentials,
        file,
        seen,
        summary: Vec::new(),
        again: Vec::new(),
    };
    println!(
        "  connected in {} ms, flags {}, form {first_form}",
        first_connect.as_millis(),
        hex(flags)
    );
    probe.detail(&format!(
        "CONNECT 1: {} ms, media_controls right after connect {}, form {first_form}",
        first_connect.as_millis(),
        hex(flags)
    ));
    probe.finish(
        1,
        &if flags.is_some() {
            format!("PASS (flags {}, form {first_form})", hex(flags))
        } else {
            format!("FAIL (no flags right after the connect, form {first_form})")
        },
    );

    if probe
        .start(
            2,
            "each media control command",
            "Prepare: open a player app, for example the TV app, and start a video that is \
             at least a few minutes long. A playlist or an episode list helps for the next \
             and previous commands. Leave the video playing in full screen.\n\
             The step: 9 commands, one at a time. Before each command the probe waits for \
             Enter, and after it the probe asks what the TV showed.\n\
             Watch: the video.",
        )
        .await
    {
        probe.commands().await;
    }

    if probe
        .start(
            3,
            "volume",
            "Prepare: nothing. The video can keep playing.\n\
             The step: reads the volume, changes it by 0.1 (10 percent of the range), reads \
             it again and sets the first value back.\n\
             Watch: the volume of the TV or the receiver.",
        )
        .await
    {
        probe.volumes().await;
    }

    if probe
        .start(
            4,
            "the flags follow the app",
            "Prepare: the video plays in the player app.\n\
             The step: 4 parts. The probe pauses the video. Then it tells you to go to the \
             Home Screen, to close the player app, and to open the player app again. After \
             each part it waits 3 seconds and counts the flags events.\n\
             Watch: the video pauses in the first part.",
        )
        .await
    {
        probe.flags().await;
    }

    if probe
        .start(
            5,
            "refresh",
            "Prepare: the video plays in the player app.\n\
             The step: calls refresh and counts the flags events for up to 6 seconds.\n\
             Watch: nothing changes on the TV.",
        )
        .await
    {
        probe.refresh().await;
    }

    let mut second_connect = None;
    if probe
        .start(
            6,
            "close, connect again, pause and play",
            "Prepare: the video plays in the player app.\n\
             The step: closes the connection and connects again. Then it sends Pause and \
             Play, with Enter before each and a question after each.\n\
             Watch: the video.",
        )
        .await
    {
        second_connect = probe.again().await;
    }
    let second_form = form();

    let time = stamp().1;
    let closed = probe.tv.close().await;
    probe.sent(&time, "close()", &format!("{closed:?}"));

    let mut lines = vec!["SUMMARY".to_owned(), "  step  result".to_owned()];
    for (step, result) in &probe.summary {
        lines.push(format!("  {step:<4}  {result}"));
    }
    lines.push(format!("  form of the first connection: {first_form}"));
    lines.push(format!("  first connect: {} ms", first_connect.as_millis()));
    match second_connect {
        Some(took) => {
            lines.push(format!("  form of the second connection: {second_form}"));
            lines.push(format!("  second connect: {} ms", took.as_millis()));
        }
        None => lines.push("  second connect: not run".to_owned()),
    }
    if probe.again.is_empty() {
        lines.push("  commands sent again as `_mcc`: none".to_owned());
    } else {
        lines.push("  commands sent again as `_mcc`:".to_owned());
        for line in &probe.again {
            lines.push(format!("    {line}"));
        }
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
