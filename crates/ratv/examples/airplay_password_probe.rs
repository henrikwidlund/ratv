//! Guided device probe for the AirPlay password ("Require Password" in the AirPlay settings of
//! the Apple TV).
//!
//! ```text
//! AIRPLAY_PASSWORD=... cargo run -p ratv --example airplay_password_probe \
//!     --features companion,mrp -- \
//!     pair <companion ip:port> <airplay ip:port> <new credentials file> <second new credentials file>
//! AIRPLAY_PASSWORD=... AIRPLAY_WRONG_PASSWORD=... cargo run -p ratv \
//!     --example airplay_password_probe --features companion,mrp -- \
//!     wrong <airplay ip:port> <credentials file> --wrong-passwords
//! ```
//!
//! Turn "Require Password" on before both checks. Each step says what it does and waits for
//! Enter (`s` and Enter skips the step). Each connect is logged with its time (UTC), how long it
//! took and its result.
//!
//! `pair`: with `AIRPLAY_PASSWORD` as the pairing secret (the Apple TV shows no PIN while the
//! setting is on):
//!
//! 1. Pairs a new client over Companion and saves the key to the first file.
//! 2. One Companion connect with the new key.
//! 3. One MRP connect with the new key and the password.
//! 4. Pairs a second new client over AirPlay and saves the key to the second file.
//! 5. One MRP connect with the second key and the password.
//!
//! Each pairing adds one paired device on the Apple TV.
//!
//! `wrong`: with a client that is already paired:
//!
//! 1. One MRP connect with `AIRPLAY_WRONG_PASSWORD`, then a question about the screen.
//! 2. Nine more. The step stops when the error text changes.
//! 3. Three connects with no password.
//! 4. One connect with `AIRPLAY_PASSWORD`.
//! 5. You turn "Require Password" off. One connect with `AIRPLAY_PASSWORD`.
//!
//! The Apple TV may lock AirPlay for a time after wrong passwords, so `wrong` runs only with
//! `--wrong-passwords`.
//!
//! The passwords are not printed and not written to the results file. Results go to
//! `docs/handover-files/airplay-password-probe/<date>T<time>Z.txt`. Do not commit them.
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

/// Reads a password from the environment. Fails when it is not set or empty.
fn password(name: &str) -> Res<SecretString> {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => Ok(SecretString::from(value)),
        _ => Err(format!("set {name}").into()),
    }
}

struct Probe {
    addr: SocketAddr,
    credentials: Credentials,
    file: File,
    /// Replaced in each line, in case an error text or an answer holds one.
    secrets: Vec<SecretString>,
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        let mut text = text.to_owned();
        for secret in &self.secrets {
            text = text.replace(secret.expose_secret(), "<password>");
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

    /// One MRP connect. Logs the result and gives the error text, `None` when it connected.
    async fn connect(&mut self, label: &str, password: Option<&SecretString>) -> Option<String> {
        let mut options = ClientOptions::default();
        options.airplay_password = password.cloned();
        self.line(&format!("SEND MRP connect, {label}"));
        let start = Instant::now();
        let result = Client::connect(self.addr, &self.credentials, &options).await;
        let ms = start.elapsed().as_millis();
        match result {
            Ok(client) => {
                self.line(&format!("RESULT {label}: connected, {ms} ms"));
                let closed = client.close().await;
                self.line(&format!("CLOSE {label}: {closed:?}"));
                None
            }
            Err(err) => {
                let text = err.to_string();
                self.line(&format!(
                    "RESULT {label}: failed, {ms} ms, error \"{text}\", password required {}, \
                     password rejected {}, password locked {}",
                    err.is_password_required(),
                    err.is_password_rejected(),
                    err.is_password_locked()
                ));
                Some(text)
            }
        }
    }

    /// Asks a question and logs the answer.
    async fn answer(&mut self, label: &str, question: &str) {
        let answer = ask(&format!("{question} Type what you see, then Enter.")).await;
        self.line(&format!("ANSWER {label}: {answer}"));
    }
}

/// Creates the results file.
fn results(mode: &str) -> Res<(File, String)> {
    let dir = "docs/handover-files/airplay-password-probe";
    std::fs::create_dir_all(dir)?;
    let (date, time) = stamp();
    let path = format!("{dir}/{date}T{}Z-{mode}.txt", time.replace(':', "-"));
    Ok((File::create(&path)?, path))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("pair") => pair(&args[1..]).await,
        Some("wrong") => wrong(&args[1..]).await,
        _ => Err("first argument: pair or wrong".into()),
    }
}

/// Pairs with `AIRPLAY_PASSWORD` as the secret and saves the credentials to the new file `path`.
/// Removes the file when pairing fails.
async fn pair_with_password(
    over: &str,
    addr: SocketAddr,
    password: &SecretString,
    path: &str,
) -> Res<Credentials> {
    // The file is created before pairing: the TV keeps a pairing that is not saved.
    let file = credentials::create(path)?;
    let paired = async {
        let options = PairOptions::default();
        let credentials = if over == "Companion" {
            let prompt = companion::pair(addr, &options).await?;
            prompt.finish_with_password(password).await?
        } else {
            let prompt = ratv::mrp::pair(addr, &options).await?;
            prompt.finish_with_password(password).await?
        };
        credentials::write(file, &credentials)?;
        Ok::<_, Box<dyn std::error::Error>>(credentials)
    }
    .await;
    if paired.is_err() {
        let _ = std::fs::remove_file(path);
    }
    paired
}

/// Check 1: pairing with the setting on, with the password as the secret.
async fn pair(args: &[String]) -> Res<()> {
    let companion_addr: SocketAddr = args.first().ok_or("missing Companion address")?.parse()?;
    let addr: SocketAddr = args.get(1).ok_or("missing AirPlay address")?.parse()?;
    let path = args.get(2).ok_or("missing credentials file")?;
    let airplay_path = args.get(3).ok_or("missing second credentials file")?;
    let right = password("AIRPLAY_PASSWORD")?;

    ask(
        "Prepare: \"Require Password\" is ON in the AirPlay settings of the Apple TV, and you can \
         see its screen.\n\
         Step 1 pairs a new client over Companion with the password. This adds one paired device \
         on the Apple TV.\n\
         Watch: the Apple TV shows no PIN.\n\
         Enter starts the pairing. Ctrl-C ends the run.",
    )
    .await;
    let (results_file, results_path) = results("pair")?;
    let credentials = match pair_with_password("Companion", companion_addr, &right, path).await {
        Ok(credentials) => credentials,
        Err(err) => {
            let _ = std::fs::remove_file(&results_path);
            return Err(err);
        }
    };

    let mut probe = Probe {
        addr,
        credentials,
        file: results_file,
        secrets: vec![right.clone()],
    };
    probe.line(&format!(
        "airplay_password_probe pair, {}, Require Password on",
        stamp().0
    ));
    probe.line("STEP 1: paired over Companion with the password, credentials saved");
    probe
        .answer(
            "step 1",
            "Did the Apple TV show a PIN, a dialog or a message?",
        )
        .await;

    if probe
        .go(
            "STEP 2",
            "one Companion connect with the new key, then close",
        )
        .await
    {
        probe.line("SEND Companion connect");
        let start = Instant::now();
        let options = ClientOptions::default();
        let result = companion::Client::connect(companion_addr, &probe.credentials, &options).await;
        let ms = start.elapsed().as_millis();
        match result {
            Ok(client) => {
                probe.line(&format!("RESULT Companion: connected, {ms} ms"));
                let closed = client.close().await;
                probe.line(&format!("CLOSE Companion: {closed:?}"));
            }
            Err(err) => probe.line(&format!(
                "RESULT Companion: failed, {ms} ms, error \"{err}\""
            )),
        }
    }

    if probe
        .go(
            "STEP 3",
            "one MRP connect with the new key and the right password",
        )
        .await
    {
        probe
            .connect("Companion key, right password", Some(&right))
            .await;
    }

    if probe
        .go(
            "STEP 4",
            "pair a second new client over AirPlay with the password. This adds one more paired \
             device on the Apple TV. Watch: the Apple TV shows no PIN",
        )
        .await
    {
        probe.line("SEND AirPlay pairing with the password");
        match pair_with_password("AirPlay", addr, &right, airplay_path).await {
            Ok(credentials) => {
                probe.line("RESULT AirPlay pairing: paired, credentials saved");
                probe.credentials = credentials;
                probe
                    .answer(
                        "step 4",
                        "Did the Apple TV show a PIN, a dialog or a message?",
                    )
                    .await;
                if probe
                    .go(
                        "STEP 5",
                        "one MRP connect with the AirPlay key and the right password",
                    )
                    .await
                {
                    probe
                        .connect("AirPlay key, right password", Some(&right))
                        .await;
                }
            }
            Err(err) => probe.line(&format!("RESULT AirPlay pairing: failed, error \"{err}\"")),
        }
    }
    probe.line("DONE");
    println!("\nResults: {results_path}");
    Ok(())
}

/// Check 2: wrong passwords with a client that is already paired.
async fn wrong(args: &[String]) -> Res<()> {
    let addr: SocketAddr = args.first().ok_or("missing AirPlay address")?.parse()?;
    let credentials = credentials::load(args.get(1).ok_or("missing credentials file")?)?;
    if args.get(2).map(String::as_str) != Some("--wrong-passwords") {
        return Err(
            "this check sends wrong passwords, and the Apple TV may lock AirPlay for a time: \
             add --wrong-passwords after the credentials file to run it"
                .into(),
        );
    }
    let right = password("AIRPLAY_PASSWORD")?;
    let bad = password("AIRPLAY_WRONG_PASSWORD")?;
    if right.expose_secret() == bad.expose_secret() {
        return Err("AIRPLAY_WRONG_PASSWORD must differ from AIRPLAY_PASSWORD".into());
    }

    let (file, path) = results("wrong")?;
    let mut probe = Probe {
        addr,
        credentials,
        file,
        secrets: vec![right.clone(), bad.clone()],
    };
    probe.line(&format!(
        "airplay_password_probe wrong, {}, Require Password on",
        stamp().0
    ));
    ask(
        "Prepare: \"Require Password\" is ON in the AirPlay settings of the Apple TV, and you can \
         see its screen.\nEnter goes to step 1. Ctrl-C ends the run.",
    )
    .await;

    let mut first = None;
    if probe
        .go(
            "STEP 1",
            "one MRP connect with a wrong password. Watch the screen of the Apple TV",
        )
        .await
    {
        first = probe.connect("wrong password 1 of 10", Some(&bad)).await;
        probe
            .answer(
                "step 1",
                "What does the Apple TV show (a wait, a lock, a dialog, nothing)?",
            )
            .await;
    }

    if probe
        .go(
            "STEP 2",
            "nine more MRP connects with a wrong password, one right after the other. The step \
             stops when the error text changes",
        )
        .await
    {
        for n in 2..=10 {
            let error = probe
                .connect(&format!("wrong password {n} of 10"), Some(&bad))
                .await;
            if first.is_none() {
                first.clone_from(&error);
            }
            if error != first {
                probe.line(&format!(
                    "STOPPED step 2 at connect {n}: the result changed"
                ));
                break;
            }
        }
        probe
            .answer("step 2", "What does the Apple TV show now?")
            .await;
    }

    if probe
        .go("STEP 3", "three MRP connects with no password")
        .await
    {
        for n in 1..=3 {
            probe.connect(&format!("no password {n} of 3"), None).await;
        }
    }

    if probe
        .go("STEP 4", "one MRP connect with the right password")
        .await
    {
        probe.connect("right password", Some(&right)).await;
    }

    ask(
        "Now turn \"Require Password\" OFF in the AirPlay settings of the Apple TV.\n\
         Enter goes to step 5 when it is off.",
    )
    .await;
    probe.line("Require Password off (the person said so)");
    if probe
        .go(
            "STEP 5",
            "one MRP connect with a password set, while the Apple TV asks for none",
        )
        .await
    {
        probe
            .connect("right password, setting off", Some(&right))
            .await;
    }
    probe.line("DONE");
    println!("\nResults: {path}");
    Ok(())
}
