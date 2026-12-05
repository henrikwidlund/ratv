//! Checks which requests make the device send its current state again on an
//! open connection. Reads commands from stdin, one per line, and prints what
//! the device sends, with the time since start.
//!
//! ```text
//! cargo run --example refresh_probe --features companion,mrp,discovery -- <credentials file> <ip>
//! ```
//!
//! Commands:
//!
//! - `state`: print the stored values
//! - `interest`: register the `_iMC` and `MediaControlStatus` events again
//! - `reinterest`: remove interest in these events, then register it again
//! - `cnp`: Companion now playing fetch
//! - `actions`: Companion supported actions fetch
//! - `queue`: MRP playback queue request
//! - `all`: `interest`, `cnp`, `actions` and `queue`
//! - `mark <text>`: print a mark
//! - `quit`
//!
//! All commands only read state. Set `RUST_LOG=ratv=trace` to log messages.

#[path = "common/credentials.rs"]
mod credentials;
#[path = "common/host.rs"]
mod host;

use std::net::SocketAddr;

use ratv::companion::Event;
use ratv::discovery::{ScanOptions, scan};
use ratv::{AppleTv, ClientOptions, Endpoints};
use ratv_companion::message::{FetchSupportedActions, Interest, event};
use ratv_companion::now_playing::FetchNowPlaying;
use ratv_mrp::Envelope;
use ratv_mrp::proto::{
    PlaybackQueueRequestMessage, SetNowPlayingClientMessage, SetNowPlayingPlayerMessage,
    SetStateMessage, UpdateContentItemMessage,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

const MEDIA_EVENTS: &[&str] = &[event::MEDIA_CONTROL, event::MEDIA_CONTROL_STATUS];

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
    print_state(&tv, start);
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

fn print_state(tv: &AppleTv, start: Instant) {
    let flags = tv.media_controls();
    let np = tv.now_playing().borrow().clone();
    println!(
        "[{:7.2}] STATE flags {flags:?}, now playing: app {:?}, state {:?}, title {:?}",
        t(start),
        np.app,
        np.state,
        np.title
    );
    if let Some(c) = tv.companion() {
        let cnp = c.now_playing().borrow().clone();
        println!(
            "[{:7.2}] STATE companion now playing: app {:?}, state {:?}, title {:?}",
            t(start),
            cnp.app,
            cnp.state,
            cnp.title
        );
    }
}

async fn run(tv: &AppleTv, start: Instant) -> Result<(), Box<dyn std::error::Error>> {
    let companion = tv.companion().ok_or("Companion not connected")?;
    let mrp = tv.mrp().ok_or("MRP not connected")?;
    let mut events = companion.events();
    let mut messages = mrp.messages();
    let mut now_playing = tv.now_playing();
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Some(line) = line? else { break };
                let line = line.trim();
                if line == "quit" {
                    break;
                }
                command(tv, line, start).await;
            }
            e = events.recv() => match e {
                Ok(e) => print_event(e, start),
                Err(RecvError::Lagged(n)) => println!("[{:7.2}] lagged {n}", t(start)),
                Err(RecvError::Closed) => break,
            },
            m = messages.recv() => match m {
                Ok(m) => print_message(&m, start),
                Err(RecvError::Lagged(n)) => println!("[{:7.2}] lagged {n}", t(start)),
                Err(RecvError::Closed) => break,
            },
            r = now_playing.changed() => {
                if r.is_err() {
                    break;
                }
                let np = now_playing.borrow_and_update().clone();
                println!(
                    "[{:7.2}] WATCH now playing: app {:?}, state {:?}, title {:?}",
                    t(start),
                    np.app,
                    np.state,
                    np.title
                );
            }
        }
    }
    Ok(())
}

async fn command(tv: &AppleTv, line: &str, start: Instant) {
    let (Some(companion), Some(mrp)) = (tv.companion(), tv.mrp()) else {
        println!("not connected");
        return;
    };
    let names: &[&str] = match line {
        "all" => &["interest", "cnp", "actions", "queue"],
        other => &[other][..],
    };
    for name in names.iter().copied() {
        println!("[{:7.2}] -> {name}", t(start));
        let result = match name {
            "state" => {
                print_state(tv, start);
                Ok(())
            }
            "interest" => {
                companion
                    .send_event(&Interest {
                        register: MEDIA_EVENTS,
                        deregister: &[],
                    })
                    .await
            }
            "reinterest" => {
                let removed = companion
                    .send_event(&Interest {
                        register: &[],
                        deregister: MEDIA_EVENTS,
                    })
                    .await;
                match removed {
                    Ok(()) => {
                        companion
                            .send_event(&Interest {
                                register: MEDIA_EVENTS,
                                deregister: &[],
                            })
                            .await
                    }
                    err => err,
                }
            }
            "cnp" => companion.request(&FetchNowPlaying).await.map(|_| ()),
            "actions" => companion.request(&FetchSupportedActions).await.map(|_| ()),
            "queue" => queue(mrp, start).await,
            m if m.starts_with("mark") => {
                println!("[{:7.2}] ===== MARK {}", t(start), m[4..].trim());
                Ok(())
            }
            other => {
                println!("unknown command {other:?}");
                Ok(())
            }
        };
        match result {
            Ok(()) => println!("[{:7.2}] <- {name} ok", t(start)),
            Err(err) => println!("[{:7.2}] <- {name} failed: {err}", t(start)),
        }
    }
}

async fn queue(mrp: &ratv::mrp::Client, start: Instant) -> Result<(), ratv::Error> {
    let request = PlaybackQueueRequestMessage {
        location: Some(0),
        length: Some(1),
        include_metadata: Some(true),
        ..Default::default()
    };
    let env = mrp.request(&request).await?;
    let msg: SetStateMessage = env.payload()?;
    println!("[{:7.2}] queue reply: {}", t(start), set_state(&msg));
    Ok(())
}

fn print_event(e: Event, start: Instant) {
    match e {
        Event::MediaControl(flags) => {
            println!("[{:7.2}] EVENT MediaControl {flags:?}", t(start));
        }
        other => println!("[{:7.2}] EVENT {other:?}", t(start)),
    }
}

fn set_state(msg: &SetStateMessage) -> String {
    let titles: Vec<_> = msg
        .playback_queue
        .iter()
        .flat_map(|q| &q.content_items)
        .map(|i| i.metadata.as_ref().and_then(|m| m.title.clone()))
        .collect();
    format!(
        "state {:?}, player {:?}, queue {}, titles {titles:?}",
        msg.playback_state,
        msg.player_path,
        msg.playback_queue.is_some()
    )
}

fn print_message(env: &Envelope, start: Instant) {
    let time = t(start);
    let text = if env.is::<SetStateMessage>() {
        env.payload::<SetStateMessage>()
            .map(|m| format!("SET_STATE {}", set_state(&m)))
    } else if env.is::<SetNowPlayingClientMessage>() {
        env.payload::<SetNowPlayingClientMessage>()
            .map(|m| format!("SET_NOW_PLAYING_CLIENT {:?}", m.client))
    } else if env.is::<SetNowPlayingPlayerMessage>() {
        env.payload::<SetNowPlayingPlayerMessage>()
            .map(|m| format!("SET_NOW_PLAYING_PLAYER {:?}", m.player_path))
    } else if env.is::<UpdateContentItemMessage>() {
        env.payload::<UpdateContentItemMessage>().map(|m| {
            let titles: Vec<_> = m
                .content_items
                .iter()
                .map(|i| i.metadata.as_ref().and_then(|m| m.title.clone()))
                .collect();
            format!("UPDATE_CONTENT_ITEM titles {titles:?}")
        })
    } else {
        Ok(format!("kind {}", env.kind()))
    };
    match text {
        Ok(text) => println!("[{time:7.2}] MRP {text}"),
        Err(err) => println!("[{time:7.2}] MRP kind {} unreadable: {err}", env.kind()),
    }
}
