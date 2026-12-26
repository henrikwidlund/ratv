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
//! - `set <0.0-1.0>`: `AppleTv::set_volume` (MRP when it is connected)
//! - `cset <0.0-1.0>`: Companion `set_volume`
//! - `adjust <1-6> [nouid]`: MRP `AdjustVolumeMessage` (1, 2, 3: up small, medium, large; 4, 5, 6:
//!   down small, medium, large). Sent with the output device UID of the device, or without one with
//!   `nouid`
//! - `fade <type> [bundle id]`: MRP `AudioFadeMessage` with this fade type, for the player of the
//!   app when a bundle id is given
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
use ratv_mrp::proto::{
    AdjustVolumeMessage, AudioFadeMessage, AudioFadeResponseMessage, NowPlayingClient, PlayerPath,
};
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
        volume.capabilities.map(|c| c.0),
        volume.outputs.len()
    );
    for o in &volume.outputs {
        println!(
            "          output {} ({}): volume {:?}, muted {:?}",
            o.name, o.uid, o.volume, o.muted
        );
    }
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
                    _ => {
                        if let Some(text) = line.strip_prefix("mark ") {
                            println!("[{:7.2}] === {text}", t(start));
                        } else if let Some(level) = line.strip_prefix("set ") {
                            let result = tv.set_volume(level.trim().parse()?).await;
                            println!("[{:7.2}] SET {level}: {result:?}", t(start));
                        } else if let Some(level) = line.strip_prefix("cset ") {
                            let companion = tv.companion().ok_or("no Companion connection")?;
                            let result = companion.set_volume(level.trim().parse()?).await;
                            println!("[{:7.2}] COMPANION SET {level}: {result:?}", t(start));
                        } else if let Some(args) = line.strip_prefix("adjust ") {
                            adjust(tv, args, start)?;
                        } else if let Some(args) = line.strip_prefix("fade ") {
                            fade(tv, args, start)?;
                        } else {
                            println!("unknown command: {line}");
                        }
                    }
                }
            }
        }
    }
}

/// Sends `AdjustVolumeMessage` as a request. The answer is printed by a task,
/// so volume updates are printed while it waits.
fn adjust(tv: &AppleTv, args: &str, start: Instant) -> Result<(), Box<dyn std::error::Error>> {
    let mrp = tv.mrp().ok_or("no MRP connection")?.clone();
    let mut parts = args.split_whitespace();
    let Some(Ok(adjustment)) = parts.next().map(str::parse::<i32>) else {
        println!("usage: adjust <1-6> [nouid]");
        return Ok(());
    };
    let uid = match parts.next() {
        Some("nouid") => None,
        None => ratv_mrp::output_device_uid(mrp.device_info()).map(str::to_owned),
        Some(_) => {
            println!("usage: adjust <1-6> [nouid]");
            return Ok(());
        }
    };
    println!("[{:7.2}] SEND adjust {adjustment}, uid {uid:?}", t(start));
    let msg = AdjustVolumeMessage {
        adjustment: Some(adjustment),
        output_device_uid: uid,
        details: None,
    };
    tokio::spawn(async move {
        match mrp.request(&msg).await {
            Ok(env) => println!(
                "[{:7.2}] ANSWER adjust, payload field {:?}",
                t(start),
                env.payload_field()
            ),
            Err(e) => println!("[{:7.2}] ANSWER adjust error {e}", t(start)),
        }
    });
    Ok(())
}

/// Sends `AudioFadeMessage` as a request. The answer is printed by a task.
fn fade(tv: &AppleTv, args: &str, start: Instant) -> Result<(), Box<dyn std::error::Error>> {
    let mrp = tv.mrp().ok_or("no MRP connection")?.clone();
    let mut parts = args.split_whitespace();
    let Some(Ok(fade_type)) = parts.next().map(str::parse::<i32>) else {
        println!("usage: fade <type> [bundle id]");
        return Ok(());
    };
    let bundle = parts.next().map(str::to_owned);
    println!(
        "[{:7.2}] SEND fade {fade_type}, bundle {bundle:?}",
        t(start)
    );
    let msg = AudioFadeMessage {
        player_path: bundle.map(|bundle| PlayerPath {
            client: Some(NowPlayingClient {
                bundle_identifier: Some(bundle),
                ..Default::default()
            }),
            ..Default::default()
        }),
        fade_type: Some(fade_type),
    };
    tokio::spawn(async move {
        match mrp.request(&msg).await {
            Ok(env) => match env.payload::<AudioFadeResponseMessage>() {
                Ok(answer) => println!(
                    "[{:7.2}] ANSWER fade, duration {:?}",
                    t(start),
                    answer.fade_duration
                ),
                Err(_) => println!(
                    "[{:7.2}] ANSWER fade, payload field {:?}",
                    t(start),
                    env.payload_field()
                ),
            },
            Err(e) => println!("[{:7.2}] ANSWER fade error {e}", t(start)),
        }
    });
    Ok(())
}
