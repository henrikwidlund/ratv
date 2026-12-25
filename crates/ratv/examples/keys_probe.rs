//! Guided device probe for the keys as the iPhone remote sends them: the key codes 15, 16, 18
//! and 19, a `press` without a wait between down and up, and `click`.
//!
//! ```text
//! cargo run -p ratv --example keys_probe --features companion,mrp,discovery -- \
//!     <credentials file> <ip> [first step]
//! ```
//!
//! Each step says what to prepare and what to watch, and waits for Enter (`s` and Enter skips
//! the step). It then sends its commands, logs each one with its time (UTC), its result and
//! the power state after it, and asks what happened. The steps:
//!
//! 1. `press` of `Key::PageUp` and `Key::PageDown` (codes 15 and 16) in a long list.
//! 2. `press` of `Key::Mute` (code 18), two times, while an app plays sound.
//! 3. `control_center` (a press of code 19).
//! 4. `press` of each arrow, 20 times each: 5 steps away and 5 steps back, in 4 rounds.
//! 5. `press` of `Key::Select`, 20 times: count the reactions.
//! 6. `click` of Select, Home, the left arrow and PlayPause.
//! 7. `click(Key::TopMenu)`, which goes over MRP.
//! 8. `press(Key::Mute)` on a handle with only MRP, two times.
//!
//! Results go to `docs/handover-files/keys-probe/<date>T<time>Z.txt`. Do not commit them.
//! Set `RUST_LOG=ratv=trace` to log messages.

// A test tool: lints that only matter for library code are off.
#![allow(clippy::pedantic, clippy::nursery)]

#[path = "common/credentials.rs"]
mod credentials;
#[path = "common/host.rs"]
mod host;

use std::fs::File;
use std::io::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ratv::discovery::{ScanOptions, scan};
use ratv::{AppleTv, ClientOptions, Credentials, Endpoints, Error, Key};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 8;
/// Presses of each key in the steps 4 and 5.
const REPEATS: u32 = 20;
/// Presses in one direction before the focus goes back, in step 4.
const LEG: u32 = 5;
/// Time between two presses of the steps 4 and 5, so the focus can be counted.
const GAP: Duration = Duration::from_millis(400);
/// The device gets this long to act before the power state is logged.
const SETTLE: Duration = Duration::from_secs(2);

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

/// Prints `prompt` and reads one line. Reads off the runtime thread, so the connections stay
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

struct Probe {
    tv: AppleTv,
    endpoints: Endpoints,
    credentials: Credentials,
    file: File,
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        let line = format!("{}  {text}", stamp().1);
        println!("{line}");
        let _ = writeln!(self.file, "{line}");
    }

    /// Says what the step needs and waits for Enter. Returns false when the step is skipped.
    async fn start(&mut self, step: u32, title: &str, prepare: &str) -> bool {
        let key = ask(&format!(
            "STEP {step} of {STEPS}: {title}\n{prepare}\n\
             Enter sends the commands of this step. s + Enter skips the step."
        ))
        .await;
        let skipped = key == "s";
        let state = if skipped { "SKIPPED" } else { "START" };
        self.line(&format!("STEP {step} {state}: {title}"));
        !skipped
    }

    /// Logs the result of a command.
    fn result(&mut self, name: &str, result: &Result<(), Error>) {
        self.line(&format!("SEND {name}: {result:?}"));
    }

    /// Waits and logs the power state that the library reports.
    async fn power(&mut self) {
        tokio::time::sleep(SETTLE).await;
        let state = self.tv.last_power_state();
        self.line(&format!("power state after 2 s: {state:?}"));
    }

    /// Asks what happened and saves the answer.
    async fn answer(&mut self, question: &str) {
        let answer = ask(&format!("{question} Type what happened, then Enter.")).await;
        self.line(&format!("ANSWER: {answer}"));
    }

    /// One command with its result, the power state and a question.
    async fn one(&mut self, name: &str, result: Result<(), Error>, question: &str) {
        self.result(name, &result);
        self.power().await;
        self.answer(question).await;
    }

    /// Presses `away` [`LEG`] times and then `back` [`LEG`] times, in rounds, until each key
    /// was pressed [`REPEATS`] times. Asks whether the focus is where it started.
    async fn there_and_back(&mut self, away_name: &str, away: Key, back_name: &str, back: Key) {
        let key_name = ask(&format!(
            "Next: {LEG} x {away_name}, then {LEG} x {back_name}, {} rounds. Enter sends \
             them. s + Enter skips them.",
            REPEATS / LEG
        ))
        .await;
        if key_name == "s" {
            self.line(&format!("SKIPPED {away_name} and {back_name}"));
            return;
        }
        let mut failed = 0;
        for round in 1..=REPEATS / LEG {
            for (name, key) in [(away_name, away), (back_name, back)] {
                for i in 1..=LEG {
                    let result = self.tv.press(key).await;
                    if result.is_err() {
                        failed += 1;
                    }
                    self.result(&format!("round {round} press {name} {i}"), &result);
                    tokio::time::sleep(GAP).await;
                }
            }
        }
        self.line(&format!(
            "{REPEATS} x {away_name} and {REPEATS} x {back_name}: {failed} failed"
        ));
        self.answer(&format!(
            "Did the focus move {LEG} steps each way, and is it on the item where it started?"
        ))
        .await;
    }

    /// Presses `key` [`REPEATS`] times and asks for the count.
    async fn repeat(&mut self, name: &str, key: Key, question: &str) {
        let key_name = ask(&format!(
            "Next: {REPEATS} presses of {name}. Enter sends them. s + Enter skips them."
        ))
        .await;
        if key_name == "s" {
            self.line(&format!("SKIPPED {REPEATS} x {name}"));
            return;
        }
        let mut failed = 0;
        for i in 1..=REPEATS {
            let result = self.tv.press(key).await;
            if result.is_err() {
                failed += 1;
            }
            self.result(&format!("press {name} {i}"), &result);
            tokio::time::sleep(GAP).await;
        }
        self.line(&format!("{REPEATS} x {name}: {failed} failed"));
        self.answer(question).await;
    }
}

async fn run(probe: &mut Probe, first: u32) -> Res<()> {
    if first <= 1
        && probe
            .start(
                1,
                "press of PageUp and PageDown (codes 15 and 16)",
                "Prepare: open a long list or a long page (for example a settings list or a \
                 long text), with the focus in the middle.\n\
                 Watch: does the list move by a page, or does anything else change?",
            )
            .await
    {
        let result = probe.tv.press(Key::PageDown).await;
        probe
            .one("press PageDown", result, "PageDown: what changed?")
            .await;
        let result = probe.tv.press(Key::PageUp).await;
        probe
            .one("press PageUp", result, "PageUp: what changed?")
            .await;
    }

    if first <= 2
        && probe
            .start(
                2,
                "press of Mute (code 18), two times",
                "Prepare: start an app that plays sound and keep it playing.\n\
                 Watch: does the sound stop after the first press and come back after the \
                 second?",
            )
            .await
    {
        let result = probe.tv.press(Key::Mute).await;
        probe
            .one("press Mute", result, "First press: did the sound stop?")
            .await;
        let result = probe.tv.press(Key::Mute).await;
        probe
            .one(
                "press Mute",
                result,
                "Second press: did the sound come back?",
            )
            .await;
    }

    if first <= 3
        && probe
            .start(
                3,
                "control_center (a press of code 19)",
                "Prepare: the device is on, any screen.\n\
                 Watch: does Control Center open? Does the device stay on?",
            )
            .await
    {
        let result = probe.tv.control_center().await;
        probe
            .one(
                "control_center",
                result,
                "Did Control Center open, and did the device stay on?",
            )
            .await;
        let result = probe.tv.press(Key::Menu).await;
        probe.result("press Menu (closes Control Center)", &result);
    }

    if first <= 4
        && probe
            .start(
                4,
                "press of each arrow, 20 times each, there and back",
                "Prepare: put the focus on an item with 5 more items to its right and 5 more \
                 items below it, and remember the item.\n\
                 Watch: each round moves the focus 5 steps away and 5 steps back. After each \
                 pair of keys the focus must be on the item where it started.",
            )
            .await
    {
        probe
            .there_and_back("Right", Key::Right, "Left", Key::Left)
            .await;
        probe.there_and_back("Down", Key::Down, "Up", Key::Up).await;
    }

    if first <= 5
        && probe
            .start(
                5,
                "press of Select, 20 times",
                "Prepare: put the focus on something that shows each Select, for example a \
                 switch in Settings that flips with each Select.\n\
                 Watch: count how many times it reacts.",
            )
            .await
    {
        probe
            .repeat(
                "Select",
                Key::Select,
                "How many times did the item react? (expected 20)",
            )
            .await;
    }

    if first <= 6
        && probe
            .start(
                6,
                "click of Select, Home, the left arrow and PlayPause",
                "Prepare: start a video and pause it or let it play; the probe asks before \
                 each click, so the screen can be changed between them.\n\
                 Watch: does each click act one time, as one press of that key?",
            )
            .await
    {
        for (name, key, prepare) in [
            (
                "PlayPause",
                Key::PlayPause,
                "a video plays or is paused in the front",
            ),
            (
                "Left",
                Key::Left,
                "the focus is in a row, not at its left end",
            ),
            (
                "Select",
                Key::Select,
                "the focus is on an item that shows a Select",
            ),
            ("Home", Key::Home, "an app is in the front"),
        ] {
            let key_name = ask(&format!(
                "Next: click of {name}. Prepare: {prepare}. Enter sends it. s + Enter skips \
                 it."
            ))
            .await;
            if key_name == "s" {
                probe.line(&format!("SKIPPED click {name}"));
                continue;
            }
            let result = probe.tv.click(key).await;
            probe
                .one(
                    &format!("click {name}"),
                    result,
                    &format!("click of {name}: what happened, and how many times?"),
                )
                .await;
        }
    }

    if first <= 7
        && probe
            .start(
                7,
                "click(Key::TopMenu), over MRP",
                "Prepare: open an app, some screens deep.\n\
                 Watch: what does the device do? (TopMenu depends on the app.)",
            )
            .await
    {
        let result = probe.tv.click(Key::TopMenu).await;
        probe
            .one("click TopMenu", result, "TopMenu: what happened?")
            .await;
    }

    if first <= 8
        && probe
            .start(
                8,
                "press(Key::Mute) on a handle with only MRP, two times",
                "Prepare: start an app that plays sound and keep it playing.\n\
                 Watch: does the sound stop after the first press and come back after the \
                 second?",
            )
            .await
    {
        let only_mrp = Endpoints::new(None, probe.endpoints.airplay);
        let tv = AppleTv::connect(&only_mrp, &probe.credentials, &ClientOptions::default()).await?;
        probe.line(&format!(
            "second handle: Companion {}, MRP {}",
            tv.companion().is_some(),
            tv.mrp().is_some()
        ));
        let result = tv.press(Key::Mute).await;
        probe
            .one(
                "press Mute (MRP only)",
                result,
                "First press: did the sound stop?",
            )
            .await;
        let result = tv.press(Key::Mute).await;
        probe
            .one(
                "press Mute (MRP only)",
                result,
                "Second press: did the sound come back?",
            )
            .await;
        tv.close().await?;
    }
    probe.line("DONE");
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let credentials = credentials::load(args.first().ok_or("missing credentials file")?)?;
    let addr = host::mdns_addr(args.get(1).ok_or("missing address")?).ok_or("bad address")?;
    let first: u32 = match args.get(2) {
        Some(step) => step.parse().map_err(|_| "bad first step")?,
        None => 1,
    };

    let mut options = ScanOptions::default();
    if addr.is_ipv6() {
        options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
    }
    options.targets = vec![addr];
    let devices = scan(&options).await?;
    let device = devices.first().ok_or("device not found")?;
    let endpoints = Endpoints::from(device);
    let tv = AppleTv::connect(&endpoints, &credentials, &ClientOptions::default()).await?;

    let dir = "docs/handover-files/keys-probe";
    std::fs::create_dir_all(dir)?;
    let (date, time) = stamp();
    let path = format!("{dir}/{date}T{}Z.txt", time.replace(':', "-"));
    let file = File::create(&path)?;
    let mut probe = Probe {
        tv,
        endpoints,
        credentials,
        file,
    };
    probe.line(&format!(
        "keys_probe, {date}, first step {first}, Companion {}, MRP {}, power state {:?}",
        probe.tv.companion().is_some(),
        probe.tv.mrp().is_some(),
        probe.tv.last_power_state()
    ));

    let result = run(&mut probe, first).await;
    let closed = probe.tv.close().await;
    println!("\nResults: {path}");
    result?;
    closed?;
    Ok(())
}
