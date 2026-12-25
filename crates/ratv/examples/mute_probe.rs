//! Guided device probe for the MRP button `Mute`: does it mute the device?
//!
//! ```text
//! cargo run -p ratv --example mute_probe --features companion,mrp,discovery -- \
//!     <credentials file> <ip>
//! ```
//!
//! Start an app that plays sound first. Each step says what it sends, waits for Enter (`s` and
//! Enter skips the step), sends its command, logs it with its time (UTC) and the MRP volume
//! state after it, and asks whether the sound stopped. The steps:
//!
//! 1. The MRP volume state.
//! 2. Control: `set_muted(true)`, then `set_muted(false)`.
//! 3. The MRP button `Mute`, two presses.
//! 4. The Companion key code 18, two presses.
//!
//! Results go to `docs/handover-files/mute-probe/<date>T<time>Z.txt`. Do not commit them.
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

use ratv::companion::HidCommand;
use ratv::discovery::{ScanOptions, scan};
use ratv::mrp::Button;
use ratv::{AppleTv, ClientOptions, Endpoints};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// The device gets this long to report a new volume state after a command.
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
    file: File,
}

impl Probe {
    /// Writes a line to the screen and to the results file, with the time of day (UTC).
    fn line(&mut self, text: &str) {
        let line = format!("{}  {text}", stamp().1);
        println!("{line}");
        let _ = writeln!(self.file, "{line}");
    }

    /// Logs the MRP volume state.
    fn state(&mut self, label: &str) -> Res<()> {
        let volume = self.tv.volume().ok_or("no MRP connection")?;
        let text = {
            let v = volume.borrow();
            format!(
                "{label}: muted {:?}, level {:?}, available {:?}, capabilities {:?}",
                v.muted,
                v.level,
                v.available,
                v.capabilities.map(|c| c.0)
            )
        };
        self.line(&text);
        Ok(())
    }

    /// One command: waits for Enter, sends it, logs the result and the volume state, and asks
    /// what happened.
    async fn command(&mut self, name: &str, question: &str) -> Res<()> {
        let key = ask(&format!(
            "Next: {name}. Watch: does the sound stop or come back?\n\
             Enter sends the command. s + Enter skips it."
        ))
        .await;
        if key == "s" {
            self.line(&format!("SKIPPED {name}"));
            return Ok(());
        }
        self.state("before")?;
        self.line(&format!("SEND {name}"));
        let result = match name {
            "set_muted(true)" => self.tv.set_muted(true).await,
            "set_muted(false)" => self.tv.set_muted(false).await,
            "MRP button Mute" => {
                let mrp = self.tv.mrp().ok_or("no MRP connection")?;
                mrp.press(Button::Mute).await
            }
            "Companion code 18" => {
                let companion = self.tv.companion().ok_or("no Companion connection")?;
                companion.press(HidCommand::Mute).await
            }
            _ => return Err("unknown command".into()),
        };
        self.line(&format!("RESULT {name}: {result:?}"));
        tokio::time::sleep(SETTLE).await;
        self.state("after 2 s")?;
        let answer = ask(&format!("{question} Type what happened, then Enter.")).await;
        self.line(&format!("ANSWER {name}: {answer}"));
        Ok(())
    }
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

    let mut options = ScanOptions::default();
    if addr.is_ipv6() {
        options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
    }
    options.targets = vec![addr];
    let devices = scan(&options).await?;
    let device = devices.first().ok_or("device not found")?;
    let tv = AppleTv::connect(
        &Endpoints::from(device),
        &credentials,
        &ClientOptions::default(),
    )
    .await?;

    let dir = "docs/handover-files/mute-probe";
    std::fs::create_dir_all(dir)?;
    let (date, time) = stamp();
    let path = format!("{dir}/{date}T{}Z.txt", time.replace(':', "-"));
    let file = File::create(&path)?;
    let mut probe = Probe { tv, file };
    probe.line(&format!(
        "mute_probe, {date}, Companion {}, MRP {}",
        probe.tv.companion().is_some(),
        probe.tv.mrp().is_some()
    ));

    let result = run(&mut probe).await;
    let closed = probe.tv.close().await;
    println!("\nResults: {path}");
    result?;
    closed?;
    Ok(())
}

async fn run(probe: &mut Probe) -> Res<()> {
    ask(
        "Prepare: start an app that plays sound, and keep it playing for the whole run.\n\
         Enter starts step 1 (it only reads the volume state).",
    )
    .await;
    probe.line("STEP 1: the MRP volume state");
    probe.state("state")?;

    probe.line("STEP 2: control, the MRP mute command");
    probe
        .command("set_muted(true)", "Did the sound stop?")
        .await?;
    probe
        .command("set_muted(false)", "Did the sound come back?")
        .await?;

    probe.line("STEP 3: the MRP button Mute");
    probe
        .command("MRP button Mute", "First press. Did the sound stop?")
        .await?;
    probe
        .command("MRP button Mute", "Second press. Did the sound come back?")
        .await?;

    probe.line("STEP 4: the Companion key code 18");
    probe
        .command("Companion code 18", "First press. Did the sound stop?")
        .await?;
    probe
        .command(
            "Companion code 18",
            "Second press. Did the sound come back?",
        )
        .await?;
    probe.line("DONE");
    Ok(())
}
