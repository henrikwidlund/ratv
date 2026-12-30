//! Guided device probe for "Allow Access" set to "Only People Sharing This Home" in the AirPlay
//! settings of the Apple TV.
//!
//! ```text
//! cargo run -p ratv --example pairing_disabled_probe --features companion,mrp -- \
//!     <companion ip:port> <airplay ip:port> <credentials file>
//! ```
//!
//! Set "Only People Sharing This Home" before the run. Each step says what it does and waits
//! for Enter (`s` and Enter skips the step). Each connect and each pairing start is logged with
//! its time (UTC), how long it took and its result.
//!
//! 1. One Companion connect with the stored key.
//! 2. One MRP connect with the stored key.
//! 3. The start of a Companion pairing. No PIN is sent, so no pairing is added.
//! 4. The start of an AirPlay pairing. No PIN is sent, so no pairing is added.
//! 5. You set "Allow Access" back. One Companion connect and one MRP connect.
//!
//! Set `AIRPLAY_PASSWORD` when "Require Password" is on; it is used for the MRP connects, and it
//! is not printed and not written to the results file. Results go to
//! `docs/handover-files/pairing-disabled-probe/<date>T<time>Z.txt`. Do not commit them.
//! Set `RUST_LOG=ratv=trace` to log messages.

#![allow(
    clippy::pedantic,
    clippy::nursery,
    reason = "a test tool: lints that only matter for library code are off"
)]

#[path = "common/credentials.rs"]
mod credentials;

use std::fs::File;
use std::io::Write as _;
use std::net::SocketAddr;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ratv::mrp::{Client, ClientOptions};
use ratv::{Credentials, ExposeSecret, PairOptions, SecretString, companion};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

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

/// Prints `prompt` and reads one line.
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
    companion: SocketAddr,
    airplay: SocketAddr,
    credentials: Credentials,
    password: Option<SecretString>,
    file: File,
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        let mut text = text.to_owned();
        if let Some(password) = &self.password {
            text = text.replace(password.expose_secret(), "<password>");
        }
        let line = format!("{}  {text}", stamp().1);
        println!("{line}");
        let _ = writeln!(self.file, "{line}");
    }

    /// Asks before a step. False when the person skips it.
    async fn go(&mut self, step: &str, what: &str) -> bool {
        let key = ask(&format!(
            "{step}: {what}\nEnter runs the step. s + Enter skips it."
        ))
        .await;
        if key == "s" {
            self.line(&format!("SKIPPED {step}"));
            return false;
        }
        self.line(&format!("{step}: {what}"));
        true
    }

    /// Asks a question and logs the answer.
    async fn answer(&mut self, label: &str, question: &str) {
        let answer = ask(&format!("{question} Type what you see, then Enter.")).await;
        self.line(&format!("ANSWER {label}: {answer}"));
    }

    /// One Companion connect with the stored key, then close.
    async fn connect_companion(&mut self, label: &str) {
        self.line(&format!("SEND Companion connect, {label}"));
        let start = Instant::now();
        let options = ClientOptions::default();
        let result = companion::Client::connect(self.companion, &self.credentials, &options).await;
        let ms = start.elapsed().as_millis();
        match result {
            Ok(client) => {
                self.line(&format!("RESULT Companion {label}: connected, {ms} ms"));
                let closed = client.close().await;
                self.line(&format!("CLOSE Companion {label}: {closed:?}"));
            }
            Err(err) => self.line(&format!(
                "RESULT Companion {label}: failed, {ms} ms, error \"{err}\", debug {err:?}"
            )),
        }
    }

    /// One MRP connect with the stored key, then close.
    async fn connect_mrp(&mut self, label: &str) {
        let mut options = ClientOptions::default();
        options.airplay_password.clone_from(&self.password);
        self.line(&format!("SEND MRP connect, {label}"));
        let start = Instant::now();
        let result = Client::connect(self.airplay, &self.credentials, &options).await;
        let ms = start.elapsed().as_millis();
        match result {
            Ok(client) => {
                self.line(&format!("RESULT MRP {label}: connected, {ms} ms"));
                let closed = client.close().await;
                self.line(&format!("CLOSE MRP {label}: {closed:?}"));
            }
            Err(err) => self.line(&format!(
                "RESULT MRP {label}: failed, {ms} ms, error \"{err}\", debug {err:?}"
            )),
        }
    }

    /// Starts a pairing over `over` and logs the result. Sends no PIN.
    async fn pair_start(&mut self, over: &str) {
        self.line(&format!("SEND {over} pairing start"));
        let start = Instant::now();
        let options = PairOptions::default();
        // The prompt is kept until the answer, so the device keeps its dialog.
        let (text, prompt): (String, Option<Box<dyn std::any::Any>>) = if over == "Companion" {
            match companion::pair(self.companion, &options).await {
                Ok(prompt) => ("the device waits for a PIN".into(), Some(Box::new(prompt))),
                Err(err) => (
                    format!(
                        "failed, error \"{err}\", debug {err:?}, rejected {}",
                        err.is_rejected()
                    ),
                    None,
                ),
            }
        } else {
            match ratv::mrp::pair(self.airplay, &options).await {
                Ok(prompt) => ("the device waits for a PIN".into(), Some(Box::new(prompt))),
                Err(err) => (
                    format!(
                        "failed, error \"{err}\", debug {err:?}, rejected {}",
                        err.is_rejected()
                    ),
                    None,
                ),
            }
        };
        let ms = start.elapsed().as_millis();
        self.line(&format!("RESULT {over} pairing start: {text}, {ms} ms"));
        self.answer(
            &format!("{over} pairing start"),
            "Does the Apple TV show a PIN, a dialog or a message?",
        )
        .await;
        drop(prompt);
        self.line(&format!("{over} pairing ended with no PIN sent"));
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let companion: SocketAddr = args.first().ok_or("missing Companion address")?.parse()?;
    let airplay: SocketAddr = args.get(1).ok_or("missing AirPlay address")?.parse()?;
    let credentials = credentials::load(args.get(2).ok_or("missing credentials file")?)?;
    let password = std::env::var("AIRPLAY_PASSWORD")
        .ok()
        .filter(|p| !p.is_empty())
        .map(SecretString::from);

    ask(
        "Prepare: \"Allow Access\" is \"Only People Sharing This Home\" in the AirPlay settings of \
         the Apple TV, and you can see its screen.\n\
         No step sends a PIN, so no pairing is added.\n\
         Enter goes to step 1. Ctrl-C ends the run.",
    )
    .await;
    let dir = "docs/handover-files/pairing-disabled-probe";
    std::fs::create_dir_all(dir)?;
    let (date, time) = stamp();
    let path = format!("{dir}/{date}T{}Z.txt", time.replace(':', "-"));
    let mut probe = Probe {
        companion,
        airplay,
        credentials,
        password,
        file: File::create(&path)?,
    };
    probe.line(&format!(
        "pairing_disabled_probe, {date}, Only People Sharing This Home, password set: {}",
        probe.password.is_some()
    ));

    if probe
        .go("STEP 1", "one Companion connect with the stored key")
        .await
    {
        probe.connect_companion("home only").await;
    }
    if probe
        .go("STEP 2", "one MRP connect with the stored key")
        .await
    {
        probe.connect_mrp("home only").await;
    }
    if probe
        .go(
            "STEP 3",
            "start a Companion pairing, with no PIN sent. Watch the screen of the Apple TV",
        )
        .await
    {
        probe.pair_start("Companion").await;
    }
    if probe
        .go(
            "STEP 4",
            "start an AirPlay pairing, with no PIN sent. Watch the screen of the Apple TV",
        )
        .await
    {
        probe.pair_start("AirPlay").await;
    }

    let setting = ask(
        "Now set \"Allow Access\" back to what it was before the run.\n\
         Type the name of that setting, then Enter.",
    )
    .await;
    probe.line(&format!(
        "Allow Access set to: {setting} (the person said so)"
    ));
    if probe
        .go(
            "STEP 5",
            "one Companion connect and one MRP connect with the stored key",
        )
        .await
    {
        probe.connect_companion("setting back").await;
        probe.connect_mrp("setting back").await;
    }
    probe.line("DONE");
    println!("\nResults: {path}");
    Ok(())
}
