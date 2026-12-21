//! Shows what the device reports about its volume, for example with HDMI-CEC
//! audio. Prints every MRP volume update with the time since start, and runs
//! commands from stdin, one per line.
//!
//! ```text
//! cargo run --example volume_probe --features companion,mrp,discovery -- <credentials file> <ip>
//! ```
//!
//! Commands:
//!
//! - `state`: print the stored MRP volume
//! - `cvol`: Companion volume fetch (read only)
//! - `up`, `down`: press the volume key once (changes the volume by one step)
//! - `mark <text>`: print a mark
//! - `quit`
//!
//! Set `RUST_LOG=ratv=trace` to log messages.

#[path = "common/credentials.rs"]
mod credentials;
#[path = "common/host.rs"]
mod host;

use std::net::SocketAddr;

use ratv::discovery::{ScanOptions, scan};
use ratv::{AppleTv, ClientOptions, Endpoints, Key};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::time::Instant;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let credentials = args.first().ok_or("missing credentials file")?;
    let host = args.get(1).ok_or("missing address")?;
    let addr = host::mdns_addr(host).ok_or("bad address")?;
    let tv = connect(credentials, addr).await?;
    let start = Instant::now();
    println!("=== connected");
    let result = run(&tv, start).await;
    let closed = tv.close().await;
    result?;
    closed?;
    Ok(())
}

async fn connect(
    credentials: &str,
    addr: SocketAddr,
) -> Result<AppleTv, Box<dyn std::error::Error>> {
    let credentials = credentials::load(credentials)?;
    let mut options = ScanOptions::default();
    if addr.is_ipv6() {
        options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
    }
    options.targets = vec![addr];
    let devices = scan(&options).await?;
    let device = devices.first().ok_or("device not found")?;
    Ok(AppleTv::connect(
        &Endpoints::from(device),
        &credentials,
        &ClientOptions::default(),
    )
    .await?)
}

fn t(start: Instant) -> f64 {
    start.elapsed().as_secs_f64()
}

fn print_volume(label: &str, volume: &ratv::mrp::Volume, start: Instant) {
    println!(
        "[{:7.2}] {label} level {:?}, muted {:?}, available {:?}, capabilities {:?}, outputs {}",
        t(start),
        volume.level,
        volume.muted,
        volume.available,
        volume.capabilities,
        volume.outputs.len()
    );
}

async fn run(tv: &AppleTv, start: Instant) -> Result<(), Box<dyn std::error::Error>> {
    let mut volume = tv.volume().ok_or("no MRP connection")?;
    print_volume("STATE", &volume.borrow_and_update(), start);
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        tokio::select! {
            changed = volume.changed() => {
                if changed.is_err() {
                    println!("[{:7.2}] MRP closed", t(start));
                    return Ok(());
                }
                print_volume("UPDATE", &volume.borrow_and_update(), start);
            }
            line = lines.next_line() => {
                let Some(line) = line? else { return Ok(()) };
                let line = line.trim();
                match line {
                    "quit" => return Ok(()),
                    "state" => print_volume("STATE", &volume.borrow(), start),
                    "cvol" => {
                        let companion = tv.companion().ok_or("no Companion connection")?;
                        match companion.volume().await {
                            Ok(level) => println!("[{:7.2}] COMPANION level {level}", t(start)),
                            Err(e) => println!("[{:7.2}] COMPANION error {e}", t(start)),
                        }
                    }
                    "up" | "down" => {
                        let key = if line == "up" { Key::VolumeUp } else { Key::VolumeDown };
                        println!("[{:7.2}] SEND {line}", t(start));
                        if let Err(e) = tv.press(key).await {
                            println!("[{:7.2}] SEND error {e}", t(start));
                        }
                    }
                    _ => match line.strip_prefix("mark ") {
                        Some(text) => println!("[{:7.2}] === {text}", t(start)),
                        None => println!("unknown command: {line}"),
                    },
                }
            }
        }
    }
}
