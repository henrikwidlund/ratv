//! Guided device probe for touch as the iPhone remote sends it: `tap` as a Select press,
//! `swipe_direction`, `swipe` with moves of phase 2, and single touch events.
//!
//! ```text
//! cargo run -p ratv --example companion_touch_probe --features companion,mrp,discovery -- \
//!     <credentials file> <ip> [first step]
//! ```
//!
//! Each step says what to prepare and what to watch, and waits for Enter (`s` and Enter skips
//! the step). It then sends its commands, logs each one with its time (UTC) and its result,
//! and asks what happened. The steps:
//!
//! 1. `tap` on the Home Screen with an app in focus, then Menu to go back.
//! 2. `swipe_direction` in the four directions with the distances 0.6, 0.8 and 1.6. Each run swipes
//!    one way and then the same distance the opposite way.
//! 3. `swipe` with the four strokes of the `remote` example, each followed by the opposite stroke.
//! 4. `companion::Client::touch` with `Began`, `Moved` events and `Ended`, to the right and then
//!    back to the left.
//!
//! Results go to `docs/handover-files/touch-probe/<date>T<time>Z.txt`. Do not commit them.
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

use ratv::companion::TouchPhase;
use ratv::discovery::{ScanOptions, scan};
use ratv::{AppleTv, ClientOptions, Endpoints, Error, Key, SwipeDirection};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

const STEPS: u32 = 4;
/// Distances of the `swipe_direction` runs, in touch areas.
const DISTANCES: [f64; 3] = [0.6, 0.8, 1.6];
/// Duration of each swipe.
const SWIPE_TIME: Duration = Duration::from_millis(200);
/// Time between the touch events of step 4.
const TOUCH_GAP: Duration = Duration::from_millis(16);
/// Time between the way out and the way back, so the focus can be counted.
const PAUSE: Duration = Duration::from_secs(3);
/// Most Menu presses that step 1 sends to go back to the Home Screen.
const MAX_MENU: u32 = 5;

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

/// Name of a direction and the opposite direction.
fn opposite(direction: SwipeDirection) -> (&'static str, SwipeDirection) {
    match direction {
        SwipeDirection::Up => ("Up", SwipeDirection::Down),
        SwipeDirection::Down => ("Down", SwipeDirection::Up),
        SwipeDirection::Left => ("Left", SwipeDirection::Right),
        _ => ("Right", SwipeDirection::Left),
    }
}

struct Probe {
    tv: AppleTv,
    file: File,
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        self.line_at(&stamp().1, text);
    }

    /// Writes a line with a time that was taken before.
    fn line_at(&mut self, time: &str, text: &str) {
        let line = format!("{time}  {text}");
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

    /// Asks before a run of a step. Returns false when the run is skipped.
    async fn next(&mut self, name: &str, prepare: &str) -> bool {
        let key = ask(&format!(
            "Next: {name}.\nPrepare: {prepare}\nEnter sends it. s + Enter skips it."
        ))
        .await;
        if key == "s" {
            self.line(&format!("SKIPPED {name}"));
        }
        key != "s"
    }

    /// Logs the result of a command. `time` is the time before the command was sent.
    fn result(&mut self, time: &str, name: &str, result: &Result<(), Error>) {
        self.line_at(time, &format!("SEND {name}: {result:?}"));
    }

    /// Asks what happened and saves the answer.
    async fn answer(&mut self, question: &str) {
        let answer = ask(&format!("{question} Type what happened, then Enter.")).await;
        self.line(&format!("ANSWER: {answer}"));
    }

    /// Step 1: `tap`, then Menu until the Home Screen is shown again.
    async fn tap(&mut self) {
        let time = stamp().1;
        let result = self.tv.tap().await;
        self.result(&time, "tap", &result);
        self.answer("Did the app in focus open?").await;
        for i in 1..=MAX_MENU {
            let time = stamp().1;
            let result = self.tv.press(Key::Menu).await;
            self.result(&time, &format!("press Menu {i} (goes back)"), &result);
            let key = ask(
                "Is the Home Screen shown again? y + Enter: yes, the step ends. Enter alone: \
                 no, the probe sends Menu one more time.",
            )
            .await;
            self.line(&format!("ANSWER Home Screen shown: {key:?}"));
            if key == "y" {
                return;
            }
        }
        self.line(&format!("no Home Screen after {MAX_MENU} x Menu"));
    }

    /// Step 2, one run: `swipe_direction` one way, a pause, and the same call the opposite
    /// way.
    async fn direction_run(&mut self, out: SwipeDirection, distance: f64) {
        let (out_name, back) = opposite(out);
        let (back_name, _) = opposite(back);
        let name = format!(
            "swipe_direction {out_name} {distance}, 3 s pause, then swipe_direction \
             {back_name} {distance}"
        );
        let prepare = match out {
            SwipeDirection::Left | SwipeDirection::Right => {
                "put the focus in the middle of a long row, with room on both sides, and \
                 remember the item. Watch: count the steps that the focus moves on the way \
                 out, before the way back starts."
            }
            _ => {
                "put the focus in the middle of a tall grid or a long list, with room above \
                 and below, and remember the item. Watch: count the steps that the focus \
                 moves on the way out, before the way back starts."
            }
        };
        if !self.next(&name, prepare).await {
            return;
        }
        for (i, (dir_name, direction)) in
            [(out_name, out), (back_name, back)].into_iter().enumerate()
        {
            if i == 1 {
                tokio::time::sleep(PAUSE).await;
            }
            let time = stamp().1;
            let result = self
                .tv
                .swipe_direction(direction, distance, SWIPE_TIME)
                .await;
            self.result(
                &time,
                &format!("swipe_direction {dir_name} {distance} 200 ms"),
                &result,
            );
        }
        self.answer(&format!(
            "{out_name} {distance}: how many steps did the focus move on the way out?"
        ))
        .await;
        self.answer("Is the focus back on the item where it started?")
            .await;
    }

    /// Step 3, one run: a `swipe` stroke, a pause, and the opposite stroke.
    async fn swipe_run(&mut self, name: &str, from: (f64, f64), to: (f64, f64)) {
        let run = format!("swipe {name} {from:?} to {to:?}, 3 s pause, then the stroke back");
        let prepare = "put the focus in the middle of a row or a grid, with room on all \
                       sides, and remember the item. Watch: does the focus move, and does \
                       it come back?";
        if !self.next(&run, prepare).await {
            return;
        }
        for (i, (a, b)) in [(from, to), (to, from)].into_iter().enumerate() {
            if i == 1 {
                tokio::time::sleep(PAUSE).await;
            }
            let time = stamp().1;
            let result = self.tv.swipe(a, b, SWIPE_TIME).await;
            self.result(&time, &format!("swipe {a:?} to {b:?} 200 ms"), &result);
        }
        self.answer(&format!(
            "swipe {name}: did the focus move, how many steps, and is it back on the item \
             where it started?"
        ))
        .await;
    }

    /// Step 4, one stroke: `Began` at `xs[0]`, `Moved` at each later x, and `Ended` at the
    /// last x. The lines are logged after the stroke, so the log does not slow the events.
    async fn touch_stroke(&mut self, xs: &[f64]) {
        let Some(client) = self.tv.companion() else {
            self.line("no Companion connection");
            return;
        };
        let last = xs.len() - 1;
        let mut sent = Vec::with_capacity(xs.len() + 1);
        for (i, &x) in xs.iter().enumerate() {
            let phase = if i == 0 {
                TouchPhase::Began
            } else {
                tokio::time::sleep(TOUCH_GAP).await;
                TouchPhase::Moved
            };
            sent.push((stamp().1, x, phase, client.touch(x, 0.5, phase).await));
        }
        let end = client.touch(xs[last], 0.5, TouchPhase::Ended).await;
        sent.push((stamp().1, xs[last], TouchPhase::Ended, end));
        for (time, x, phase, result) in sent {
            self.result(&time, &format!("touch {x},0.5,{phase:?}"), &result);
        }
    }
}

async fn run(probe: &mut Probe, first: u32) -> Res<()> {
    if first <= 1
        && probe
            .start(
                1,
                "tap (Select down and up)",
                "Prepare: show the Home Screen, with the focus on an app.\n\
                 Watch: does the app in focus open? After your answer, the probe sends Menu \
                 to go back.",
            )
            .await
    {
        probe.tap().await;
    }

    if first <= 2
        && probe
            .start(
                2,
                "swipe_direction, four directions, distances 0.6, 0.8 and 1.6",
                "Prepare: open a screen with a long row and a tall grid, for example the \
                 Home Screen with many apps. The probe asks before each of the 12 runs.\n\
                 Watch: each run swipes one way, waits 3 s, and swipes the same distance \
                 back. Count the steps of the focus on the way out. The focus must end on \
                 the item where it started.",
            )
            .await
    {
        for out in [
            SwipeDirection::Right,
            SwipeDirection::Left,
            SwipeDirection::Down,
            SwipeDirection::Up,
        ] {
            for distance in DISTANCES {
                probe.direction_run(out, distance).await;
            }
        }
    }

    if first <= 3
        && probe
            .start(
                3,
                "swipe with the four strokes of the remote example",
                "Prepare: the same screen as for step 2. The probe asks before each of the \
                 4 runs.\n\
                 Watch: each run sends one stroke, waits 3 s, and sends the opposite stroke. \
                 Does the focus move and come back?",
            )
            .await
    {
        for (name, from, to) in [
            ("right", (0.3, 0.5), (0.7, 0.5)),
            ("left", (0.7, 0.5), (0.3, 0.5)),
            ("down", (0.5, 0.3), (0.5, 0.7)),
            ("up", (0.5, 0.7), (0.5, 0.3)),
        ] {
            probe.swipe_run(name, from, to).await;
        }
    }

    if first <= 4
        && probe
            .start(
                4,
                "touch with Began, Moved and Ended",
                "Prepare: put the focus in the middle of a long row, with room on both \
                 sides, and remember the item.\n\
                 Watch: the probe sends a stroke to the right as single touch events (16 ms \
                 apart), waits 3 s, and sends the same stroke to the left. Does the focus \
                 move and come back? After that, does anything look held: does the focus \
                 item stay tilted, or does the focus keep moving?",
            )
            .await
    {
        let right = [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        let left = [0.8, 0.7, 0.6, 0.5, 0.4, 0.3, 0.2];
        probe.touch_stroke(&right).await;
        tokio::time::sleep(PAUSE).await;
        probe.touch_stroke(&left).await;
        probe
            .answer("Did the focus move on the way out, and how many steps?")
            .await;
        probe
            .answer("Is the focus back on the item where it started?")
            .await;
        probe
            .answer(
                "Does anything look held (the focus item stays tilted, or the focus keeps \
                 moving)?",
            )
            .await;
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

    let dir = "docs/handover-files/touch-probe";
    std::fs::create_dir_all(dir)?;
    let (date, time) = stamp();
    let path = format!("{dir}/{date}T{}Z.txt", time.replace(':', "-"));
    let file = File::create(&path)?;
    let mut probe = Probe { tv, file };
    probe.line(&format!(
        "companion_touch_probe, {date}, first step {first}, Companion {}, MRP {}",
        probe.tv.companion().is_some(),
        probe.tv.mrp().is_some()
    ));

    let result = run(&mut probe, first).await;
    let closed = probe.tv.close().await;
    println!("\nResults: {path}");
    result?;
    closed?;
    Ok(())
}
