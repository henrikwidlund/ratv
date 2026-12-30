//! Guided device probe: how long after a change of "Allow Access" in the AirPlay settings of the
//! Apple TV does a scan show the new TXT values?
//!
//! ```text
//! cargo run -p ratv --example txt_change_probe --features companion,discovery -- \
//!     <ip> <companion port> <credentials file> [changes]
//! ```
//!
//! Before each change you put the focus on the named setting on the Apple TV and press Enter
//! here. The probe then sends `Select` over Companion, so the time of the change is known, and
//! scans in a loop: one scan of the address (unicast) and one scan of the multicast group, each
//! with a new socket. It logs when each scan first shows the expected value. The changes go
//! between "Only People Sharing This Home" and "Everyone", 4 by default.
//!
//! The screen shows only what to do and the result of each change. All scan lines go to
//! `docs/handover-files/txt-change-probe/<unix time>.txt`. Do not commit them.

#![allow(
    clippy::pedantic,
    clippy::nursery,
    reason = "a test tool: lints that only matter for library code are off"
)]

#[path = "common/credentials.rs"]
mod credentials;

use std::fs::File;
use std::io::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratv::ClientOptions;
use ratv::companion::{Client, HidCommand};
use ratv::discovery::{Device, MDNS_PORT, ScanOptions, ServiceKind, scan};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// How long the probe waits for the new values after a change.
const LIMIT: Duration = Duration::from_secs(90);

/// The values of one scan: AirPlay `acl`, Companion `rpFl` and the getter.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    acl: Option<String>,
    rp_fl: Option<String>,
    disabled: Option<bool>,
}

fn seen(device: &Device) -> Seen {
    let txt = |kind, key| {
        device
            .service(kind)
            .and_then(|s| s.txt.get(key))
            .map(str::to_owned)
    };
    Seen {
        acl: txt(ServiceKind::AirPlay, "acl"),
        rp_fl: txt(ServiceKind::Companion, "rpFl"),
        disabled: device.pairing_disabled(),
    }
}

/// One scan with a new socket. `unicast` asks the address itself.
async fn scan_once(ip: IpAddr, unicast: bool) -> Option<Seen> {
    let mut options = ScanOptions::default();
    options.timeout = Duration::from_millis(1500);
    if unicast {
        options.targets = vec![SocketAddr::new(ip, MDNS_PORT)];
    }
    let devices = scan(&options).await.ok()?;
    devices
        .iter()
        .find(|d| {
            [ServiceKind::Companion, ServiceKind::AirPlay]
                .into_iter()
                .any(|k| d.socket_addr(k).is_some_and(|a| a.ip() == ip))
        })
        .map(seen)
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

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

#[tokio::main(flavor = "current_thread")]
async fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ip: IpAddr = args.first().ok_or("missing ip")?.parse()?;
    let port: u16 = args.get(1).ok_or("missing Companion port")?.parse()?;
    let credentials = credentials::load(args.get(2).ok_or("missing credentials file")?)?;
    let changes: usize = args.get(3).map_or(Ok(4), |n| n.parse())?;

    let dir = "docs/handover-files/txt-change-probe";
    std::fs::create_dir_all(dir)?;
    let path = format!("{dir}/{}.txt", unix_ms() / 1000);
    let mut file = File::create(&path)?;
    let mut log = |text: &str| {
        let _ = writeln!(file, "{}  {text}", unix_ms());
    };

    let client = Client::connect(
        SocketAddr::new(ip, port),
        &credentials,
        &ClientOptions::default(),
    )
    .await?;
    log("Companion connected");

    let start = scan_once(ip, true).await;
    log(&format!("start, unicast scan: {start:?}"));
    let mut home_only = match start.as_ref().and_then(|s| s.disabled) {
        Some(value) => value,
        None => return Err("the first scan gave no value for pairing_disabled".into()),
    };
    println!(
        "The scan says: \"Allow Access\" is {}.",
        if home_only {
            "\"Only People Sharing This Home\""
        } else {
            "not \"Only People Sharing This Home\""
        }
    );

    for change in 1..=changes {
        let target = if home_only {
            "Everyone"
        } else {
            "Only People Sharing This Home"
        };
        let want = !home_only;
        let key = ask(&format!(
            "CHANGE {change} of {changes}\n\
             You do now: on the Apple TV open Settings > AirPlay and HomeKit > Allow Access and \
             put the focus on \"{target}\". Do not press Select.\n\
             The probe then: sends Select, and scans until it sees the new value (at most {} s).\n\
             Enter sends Select. s + Enter ends the probe.",
            LIMIT.as_secs()
        ))
        .await;
        if key == "s" {
            log("ended by the person");
            break;
        }
        let sent = Instant::now();
        let result = client.click(HidCommand::Select).await;
        log(&format!(
            "change {change}: SEND Select for \"{target}\": {result:?}"
        ));
        result?;

        // First time each scan kind shows the expected value.
        let mut first: [Option<Duration>; 2] = [None, None];
        let mut last: [Option<Seen>; 2] = [None, None];
        while first.iter().any(Option::is_none) && sent.elapsed() < LIMIT {
            for (i, unicast) in [true, false].into_iter().enumerate() {
                let asked = sent.elapsed();
                let got = scan_once(ip, unicast).await;
                let kind = if unicast { "unicast" } else { "multicast" };
                if got != last[i] {
                    log(&format!(
                        "change {change}: {kind} scan sent {} ms after Select: {got:?}",
                        asked.as_millis()
                    ));
                    last[i].clone_from(&got);
                }
                if first[i].is_none() && got.is_some_and(|s| s.disabled == Some(want)) {
                    first[i] = Some(asked);
                }
            }
        }
        let show = |d: Option<Duration>| {
            d.map_or_else(
                || format!("not seen in {} s", LIMIT.as_secs()),
                |d| format!("{} ms", d.as_millis()),
            )
        };
        let line = format!(
            "change {change} to \"{target}\": new value in a scan sent after: unicast {}, multicast {}",
            show(first[0]),
            show(first[1])
        );
        log(&format!("RESULT {line}"));
        println!("{line}");
        if first.iter().all(Option::is_some) {
            home_only = want;
        } else {
            let answer = ask(
                "The scans did not show the new value. What does the Apple TV show as the \
                 selected setting? Type it, then Enter.",
            )
            .await;
            log(&format!("ANSWER setting on the Apple TV: {answer}"));
            break;
        }
    }

    let end =
        ask("Done. Set \"Allow Access\" to the value you want to keep. Type its name, then Enter.")
            .await;
    log(&format!("setting at the end (the person said so): {end}"));
    let closed = client.close().await;
    log(&format!("Companion closed: {closed:?}"));
    println!("\nResults: {path}");
    Ok(())
}
