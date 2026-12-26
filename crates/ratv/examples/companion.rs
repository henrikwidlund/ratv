//! Pair with an Apple TV or send a command.
//!
//! ```text
//! cargo run --example companion -- <ip:port> pair <credentials file>
//! cargo run --example companion -- <ip:port> <credentials file> <command>
//! ```
//!
//! Commands: `up`, `down`, `left`, `right`, `select`, `menu`, `home`, `play_pause`,
//! `volume_up`, `volume_down`, `on`, `off`, `apps`, `state`, `launch=<bundle id>`.
//! The port is the one of the `_companion-link._tcp` service.
//! Set `RUST_LOG=ratv=trace` to log messages.

#[path = "common/credentials.rs"]
mod credentials;

use std::fs::File;
use std::io::BufRead;
use std::net::SocketAddr;

use ratv::companion::{self, ClientOptions, HidCommand, PairOptions};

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
    let command = args.get(2).ok_or("missing command")?;
    let client = companion::Client::connect(addr, &credentials, &ClientOptions::default()).await?;
    // Close also after a failed command.
    let result = run(&client, command).await;
    let closed = client.close().await;
    result?;
    closed?;
    Ok(())
}

/// Pairs and writes the credentials to `file`.
async fn pair(addr: SocketAddr, file: File) -> Result<(), Box<dyn std::error::Error>> {
    let prompt = companion::pair(addr, &PairOptions::default()).await?;
    println!("Enter PIN shown on the TV:");
    let pin = std::io::stdin().lock().lines().next().ok_or("no PIN")??;
    let credentials = prompt.finish(pin.trim()).await?;
    credentials::write(file, &credentials)?;
    Ok(())
}

/// Runs one command.
async fn run(client: &companion::Client, command: &str) -> Result<(), Box<dyn std::error::Error>> {
    let key = match command {
        "up" => Some(HidCommand::Up),
        "down" => Some(HidCommand::Down),
        "left" => Some(HidCommand::Left),
        "right" => Some(HidCommand::Right),
        "select" => Some(HidCommand::Select),
        "menu" => Some(HidCommand::Menu),
        "home" => Some(HidCommand::Home),
        "play_pause" => Some(HidCommand::PlayPause),
        "volume_up" => Some(HidCommand::VolumeUp),
        "volume_down" => Some(HidCommand::VolumeDown),
        _ => None,
    };
    match (key, command) {
        (Some(key), _) => client.press(key).await?,
        (None, "on") => client.turn_on().await?,
        (None, "off") => client.turn_off().await?,
        (None, "state") => println!("{:?}", client.power_state().await?),
        (None, "apps") => {
            for app in client.apps().await? {
                println!("{}\t{}", app.bundle_id, app.name);
            }
        }
        (None, "app_details") => {
            let mut index = 0;
            loop {
                let details = client.app_details(index).await?;
                let Some(app) = details.app else { break };
                let image = app.image.map_or(0, |image| image.len());
                println!(
                    "{index}\t{}\t{}\t{image} bytes\ttype {:?}\tgenre {:?}",
                    app.bundle_id, app.name, app.app_type, app.genre
                );
                index += 1;
                if index >= details.total {
                    break;
                }
            }
        }
        (None, cmd) if cmd.starts_with("launch=") => {
            client.launch_app(&cmd["launch=".len()..]).await?;
        }
        (None, cmd) => return Err(format!("unknown command {cmd}").into()),
    }
    Ok(())
}
