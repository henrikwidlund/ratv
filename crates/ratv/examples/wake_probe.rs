//! Shows what the merged now playing holds right after a connect, as a host
//! sees it when it wakes: Companion connects first, then MRP joins with
//! `connect_missing`. Prints each value with the time since the connect
//! started and the `now_playing_known` flag. Repeats in cycles.
//!
//! ```text
//! cargo run --example wake_probe --features companion,mrp,discovery -- <credentials file> <ip> [cycles] [seconds]
//! ```
//!
//! Only reads state. Set `RUST_LOG=ratv=trace` to log messages.

#[path = "common/credentials.rs"]
mod credentials;
#[path = "common/host.rs"]
mod host;

use std::time::Duration;

use ratv::discovery::{ScanOptions, scan};
use ratv::mrp::NowPlaying;
use ratv::{AppleTv, ClientOptions, Credentials, Endpoints};
use tokio::time::Instant;

/// Pause between cycles, so the device sees the old connection close.
const PAUSE: Duration = Duration::from_secs(3);

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let credentials = credentials::load(args.first().ok_or("missing credentials file")?)?;
    let host = args.get(1).ok_or("missing address")?;
    let addr = host::mdns_addr(host).ok_or("bad address")?;
    let cycles: u32 = args.get(2).map_or(Ok(3), |s| s.parse())?;
    let seconds: u64 = args.get(3).map_or(Ok(6), |s| s.parse())?;

    let mut options = ScanOptions::default();
    if addr.is_ipv6() {
        options.bind = (std::net::Ipv6Addr::UNSPECIFIED, 0).into();
    }
    options.targets = vec![addr];
    let devices = scan(&options).await?;
    let ep = Endpoints::from(devices.first().ok_or("device not found")?);

    for cycle in 1..=cycles {
        if cycle > 1 {
            tokio::time::sleep(PAUSE).await;
        }
        println!("=== cycle {cycle}");
        Box::pin(run(cycle, ep, &credentials, Duration::from_secs(seconds))).await?;
    }
    Ok(())
}

/// One connect as a waking host does it, then a watch for `watch`.
async fn run(
    cycle: u32,
    ep: Endpoints,
    credentials: &Credentials,
    watch: Duration,
) -> Result<(), Box<dyn std::error::Error>> {
    let options = ClientOptions::default();
    let start = Instant::now();
    let first =
        AppleTv::connect(&Endpoints::new(ep.companion, None), credentials, &options).await?;
    let mut last = print(cycle, start, "A connected", &first, None);

    // Phase A: Companion alone, until MRP has joined.
    let mut rx = first.now_playing();
    let join = first.connect_missing(&ep, credentials, &options);
    tokio::pin!(join);
    let joined = loop {
        tokio::select! {
            r = &mut join => break r,
            r = rx.changed() => {
                if r.is_err() {
                    break Err(ratv::Error::Closed);
                }
                last = print(cycle, start, "A change", &first, Some(&last));
            }
        }
    };
    let tv = match joined {
        Ok(Some(tv)) => tv,
        Ok(None) => first.clone(),
        Err(err) => {
            println!("[c{cycle} {:6.3}] MRP did not join: {err}", t(start));
            first.close().await?;
            return Ok(());
        }
    };

    // Phase B: both protocols, with the new handle.
    last = print(cycle, start, "B joined", &tv, Some(&last));
    let mut rx = tv.now_playing();
    let end = Instant::now() + watch;
    let mut known = tv.now_playing_known();
    loop {
        tokio::select! {
            () = tokio::time::sleep_until(end) => break,
            k = tv.wait_now_playing_known(watch), if !known => {
                known = true;
                if k {
                    println!("[c{cycle} {:6.3}] B known", t(start));
                }
            }
            r = rx.changed() => {
                if r.is_err() {
                    break;
                }
                last = print(cycle, start, "B change", &tv, Some(&last));
            }
        }
    }
    tv.close().await?;
    Ok(())
}

fn t(start: Instant) -> f64 {
    start.elapsed().as_secs_f64()
}

/// Prints the merged value and returns it. Marks a value that has less than
/// `before`: `EMPTY` for the empty value, `LOST` with the names of the
/// fields that had a value and now have none.
fn print(
    cycle: u32,
    start: Instant,
    label: &str,
    tv: &AppleTv,
    before: Option<&NowPlaying>,
) -> NowPlaying {
    let np = tv.now_playing().borrow().clone();
    let known = tv.now_playing_known();
    let time = t(start);
    if np == NowPlaying::default() {
        println!("[c{cycle} {time:6.3}] {label}: known {known}, EMPTY");
        return np;
    }
    let mut lost = Vec::new();
    if let Some(b) = before {
        for (name, had, has) in [
            ("app", b.app.is_some(), np.app.is_some()),
            ("state", b.state.is_some(), np.state.is_some()),
            ("title", b.title.is_some(), np.title.is_some()),
            ("artist", b.artist.is_some(), np.artist.is_some()),
            ("album", b.album.is_some(), np.album.is_some()),
            (
                "artwork",
                b.artwork_data.is_some(),
                np.artwork_data.is_some(),
            ),
        ] {
            if had && !has {
                lost.push(name);
            }
        }
    }
    let lost = if lost.is_empty() {
        String::new()
    } else {
        format!(", LOST {lost:?}")
    };
    println!(
        "[c{cycle} {time:6.3}] {label}: known {known}, app {:?}, state {:?}, title {:?}, artist {:?}, album {:?}, artwork {:?} bytes{lost}",
        np.app,
        np.state,
        np.title,
        np.artist,
        np.album,
        np.artwork_data.as_ref().map(bytes::Bytes::len),
    );
    np
}
