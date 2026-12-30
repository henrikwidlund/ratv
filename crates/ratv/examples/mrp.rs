//! Media Remote Protocol over AirPlay: now playing, playback and buttons.
//!
//! ```text
//! cargo run --example mrp -- <ip:port> pair <credentials file>
//! cargo run --example mrp -- <ip:port> <credentials file> <command>
//! ```
//!
//! The port is the one of the `_airplay._tcp` service (usually 7000).
//! Companion credentials from `cargo run --example companion -- <ip:port> pair <file>` also work.
//!
//! Commands: `watch` (print now playing changes for 30 s), `watch=<seconds>`,
//! `play`, `pause`, `toggle`, `next`, `previous`, `stop`, `seek=<seconds>`,
//! `skip=<seconds>`, `volume=<0..1>`, and buttons `up`, `down`, `left`,
//! `right`, `select`, `menu`, `home`.
//! Set `AIRPLAY_PASSWORD` to connect with the AirPlay password of the TV
//! ("Require Password" in its AirPlay settings).
//! Set `RUST_LOG=ratv=trace` to log messages.

#[path = "common/credentials.rs"]
mod credentials;

use std::fs::File;
use std::io::BufRead;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};

use ratv::SecretString;
use ratv::mrp::{self, Button, Client, ClientOptions, Command, PairOptions};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let addr: SocketAddr = args.first().ok_or("missing address")?.parse()?;

    if args.get(1).map(String::as_str) == Some("pair") {
        let path = args.get(2).ok_or("missing credentials file")?;
        // The file is created before pairing: the TV keeps a pairing that
        // is not saved.
        let file = credentials::create(path)?;
        if let Err(err) = pair(addr, file).await {
            let _ = std::fs::remove_file(path);
            return Err(err);
        }
        println!("saved credentials to {path}");
        return Ok(());
    }

    let credentials = credentials::load(args.get(1).ok_or("missing credentials file")?)?;
    let command = args.get(2).map_or("watch", String::as_str);

    let mut options = ClientOptions::default();
    options.airplay_password = std::env::var("AIRPLAY_PASSWORD")
        .ok()
        .filter(|password| !password.is_empty())
        .map(SecretString::from);
    let client = match Client::connect(addr, &credentials, &options).await {
        Ok(client) => client,
        Err(err) => {
            println!(
                "connect failed: {err} (password required: {}, password rejected: {})",
                err.is_password_required(),
                err.is_password_rejected()
            );
            return Err(err.into());
        }
    };
    println!("connected to {}", client.device_info().name);
    // Close also after a failed command.
    let result = run(&client, command).await;
    let closed = client.close().await;
    result?;
    closed?;
    Ok(())
}

/// Pairs and writes the credentials to `file`.
async fn pair(addr: SocketAddr, file: File) -> Result<(), Box<dyn std::error::Error>> {
    let prompt = mrp::pair(addr, &PairOptions::default()).await?;
    println!("Enter PIN shown on the TV:");
    let pin = std::io::stdin().lock().lines().next().ok_or("no PIN")??;
    let credentials = prompt.finish(pin.trim()).await?;
    credentials::write(file, &credentials)?;
    Ok(())
}

/// Runs one command.
async fn run(client: &Client, command: &str) -> Result<(), Box<dyn std::error::Error>> {
    let button = match command {
        "up" => Some(Button::Up),
        "down" => Some(Button::Down),
        "left" => Some(Button::Left),
        "right" => Some(Button::Right),
        "select" => Some(Button::Select),
        "menu" => Some(Button::Menu),
        "home" => Some(Button::Home),
        _ => None,
    };
    let value = |prefix: &str| command.strip_prefix(prefix).map(str::parse);
    match (button, command) {
        (Some(b), _) => client.press(b).await?,
        (None, "play") => client.command(Command::Play).await?,
        (None, "pause") => client.command(Command::Pause).await?,
        (None, "toggle") => client.command(Command::TogglePlayPause).await?,
        (None, "next") => client.command(Command::NextTrack).await?,
        (None, "previous") => client.command(Command::PreviousTrack).await?,
        (None, "stop") => client.command(Command::Stop).await?,
        (None, "watch") => watch(client, 30).await,
        (None, cmd) => {
            if let Some(v) = command.strip_prefix("watch=") {
                watch(client, v.parse()?).await;
            } else if let Some(v) = value("seek=") {
                client.seek(v?).await?;
            } else if let Some(v) = value("skip=") {
                client.skip(v?).await?;
            } else if let Some(v) = value("volume=") {
                client.set_volume(v? as f32).await?;
            } else {
                return Err(format!("unknown command {cmd}").into());
            }
        }
    }
    Ok(())
}

async fn watch(client: &Client, seconds: u64) {
    let mut rx = client.now_playing();
    let end = tokio::time::Instant::now() + Duration::from_secs(seconds);
    loop {
        {
            let np = rx.borrow_and_update();
            let pos = np.position_at(SystemTime::now());
            println!(
                "{:?} | {} | {} - {} | {:.0?}/{:.0?} s | app {}",
                np.state,
                np.title.as_deref().unwrap_or("-"),
                np.artist.as_deref().unwrap_or("-"),
                np.album.as_deref().unwrap_or("-"),
                pos,
                np.duration,
                np.app.as_deref().unwrap_or("-"),
            );
        }
        // Ends at the time limit and when the connection closes.
        if !matches!(tokio::time::timeout_at(end, rx.changed()).await, Ok(Ok(()))) {
            break;
        }
    }
}
