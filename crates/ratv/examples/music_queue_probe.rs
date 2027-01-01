//! Sends a playback queue of Apple Music catalog songs to the Music app and
//! prints the command results and the pushed playback states.
//!
//! The queue format is not documented. It follows a public capture of iOS 27
//! sending to tvOS 27: `PrepareForSetQueue`, then `SetPlaybackQueue` with a
//! binary plist in `systemAppPlaybackQueueData`.
//!
//! ```text
//! cargo run --example music_queue_probe -- <ip:7000> <credentials file> <song id,song id,...> [key=value ...]
//! ```
//!
//! Keys: `album=<id>` (album of the songs), `seconds=<n>` (time to print states, 20 if not
//! given), `f4=<n>`, `f5=<n>`, `f6=<n>` (values of the fields 4, 5 and 6 of the track list,
//! whose meaning is not known; the capture has 0, 1 and 1), `ip=<0|1>` (the plist value
//! `PQip`, 1 if not given), `start=<n>` (start at the song with this index: sends `PQip` 0,
//! then `PlayItemInPlaybackQueue` with the queue offset `n` and `Play`, both with `sendOptions` 0
//! and the Music player path), `wait=<ms>` (time to wait before the first
//! `PlayItemInPlaybackQueue` of `start`, 0 if not given), `hop=<n>` (move to the start song in
//! steps of at most `n` songs), `retry=<n>` (send a `PlayItemInPlaybackQueue` that fails again,
//! at most `n` times), `pause=<ms>` (time to wait before each later `PlayItemInPlaybackQueue`,
//! 0 if not given), `again=<ms>` (time to wait before a `PlayItemInPlaybackQueue` that is sent
//! again, the value of `pause` if not given).
//!
//! The ids are the numbers in `music.apple.com` links: the album id is the
//! last part of the path, the song id is the value of `i`.
//!
//! Set `RUST_LOG=ratv=trace` to log messages.

#[path = "common/credentials.rs"]
mod credentials;

use std::borrow::Cow;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use prost::encoding::encode_varint;
use ratv::mrp::{Client, ClientOptions};
use ratv_codec::bplist::Value;
use ratv_mrp::UuidText;
use ratv_mrp::proto::{
    Command, CommandOptions, NowPlayingClient, PlayerPath, SendCommandMessage,
    SendCommandResultMessage, SetStateMessage,
};

const MUSIC_BUNDLE_ID: &str = "com.apple.TVMusic";
const QUEUE_IDENTIFIER: &str = "com.apple.music.playbackqueue.tracklist";
const FEATURE_NAME: &str = "library";

/// Time to wait for each answer. The Music app may have to start first.
const ANSWER_LIMIT: Duration = Duration::from_secs(15);

fn int_field(out: &mut Vec<u8>, field: u64, value: u64) {
    encode_varint(field << 3, out);
    encode_varint(value, out);
}

fn bytes_field(out: &mut Vec<u8>, field: u64, value: &[u8]) {
    encode_varint(field << 3 | 2, out);
    encode_varint(value.len() as u64, out);
    out.extend_from_slice(value);
}

/// Builds the track list message. Field 1 of the captured message (account,
/// device id and token of the sender) is left out.
fn tracklist(songs: &[u64], album: Option<u64>, fields: [u64; 3]) -> Vec<u8> {
    let mut section = Vec::new();
    int_field(&mut section, 1, 1);
    if let Some(album) = album {
        let mut container = Vec::new();
        int_field(&mut container, 1, 1);
        int_field(&mut container, 2, album);
        bytes_field(&mut section, 2, &container);
    }
    for &song in songs {
        let mut ids = Vec::new();
        int_field(&mut ids, 1, 1);
        int_field(&mut ids, 3, song);
        int_field(&mut ids, 4, song);
        int_field(&mut ids, 5, 0);
        int_field(&mut ids, 6, 0);
        let mut item = Vec::new();
        int_field(&mut item, 1, 1);
        bytes_field(&mut item, 2, &ids);
        int_field(&mut item, 3, 0);
        bytes_field(&mut section, 3, &item);
    }
    bytes_field(&mut section, 4, FEATURE_NAME.as_bytes());

    let mut out = Vec::new();
    bytes_field(&mut out, 2, &section);
    int_field(&mut out, 4, fields[0]);
    int_field(&mut out, 5, fields[1]);
    int_field(&mut out, 6, fields[2]);
    encode_varint(7 << 3 | 1, &mut out);
    out.extend_from_slice(&4.0_f64.to_le_bytes());
    out
}

/// Builds the plist for `systemAppPlaybackQueueData`.
fn queue_data(songs: &[u64], album: Option<u64>, fields: [u64; 3], play: bool) -> Vec<u8> {
    Value::Dict(vec![
        (Cow::Borrowed("PQty"), Value::Int(7)),
        (
            Cow::Borrowed("PQci"),
            Value::String(Cow::Borrowed(QUEUE_IDENTIFIER)),
        ),
        (
            Cow::Borrowed("PQcd"),
            Value::Data(Cow::Owned(tracklist(songs, album, fields))),
        ),
        (
            Cow::Borrowed("PQfn"),
            Value::String(Cow::Borrowed(FEATURE_NAME)),
        ),
        (Cow::Borrowed("PQri"), Value::Int(0)),
        (Cow::Borrowed("PQip"), Value::Bool(play)),
    ])
    .encode()
}

/// A random UUID in upper case. Good enough for a probe.
fn new_uuid() -> UuidText {
    let mut bytes = [0; 16];
    for half in bytes.chunks_mut(8) {
        let random = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        half.copy_from_slice(&random.to_ne_bytes());
    }
    UuidText::new(bytes)
}

/// Sends `command` to the Music app and prints the result. Returns true if
/// the device reports no error.
async fn send(
    client: &Client,
    command: Command,
    send_options: u32,
    queue: Option<Vec<u8>>,
    offset: Option<i32>,
) -> Result<bool, Box<dyn std::error::Error>> {
    let msg = SendCommandMessage {
        command: Some(command as i32),
        options: Some(CommandOptions {
            command_id: Some(new_uuid().as_str().to_owned()),
            send_options: Some(send_options),
            system_app_playback_queue_data: queue.map(Into::into),
            playback_queue_offset: offset,
            ..Default::default()
        }),
        player_path: Some(PlayerPath {
            client: Some(NowPlayingClient {
                bundle_identifier: Some(MUSIC_BUNDLE_ID.to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        }),
    };
    let start = std::time::Instant::now();
    let name = command.as_str_name();
    match client.request(&msg).await {
        Ok(env) => {
            let result: SendCommandResultMessage = env.payload()?;
            println!(
                "=== {name}: {:.1} s, sendError {:?}, handlerReturnStatus {:?}, datas {:?}, result {:?}",
                start.elapsed().as_secs_f64(),
                result.send_error,
                result.handler_return_status,
                result.handler_return_status_datas,
                result.command_result,
            );
            let nested = result.command_result.and_then(|r| r.send_error);
            Ok(result.send_error.unwrap_or(0) == 0
                && result.handler_return_status.unwrap_or(0) == 0
                && nested.unwrap_or(0) == 0)
        }
        Err(err) => {
            println!(
                "=== {name}: {:.1} s, failed: {err}",
                start.elapsed().as_secs_f64()
            );
            Ok(false)
        }
    }
}

/// The options of a start index.
#[derive(Clone, Copy)]
struct Start {
    offset: i32,
    wait: u64,
    hop: i32,
    retry: u64,
    pause: u64,
    again: u64,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let addr = args.first().ok_or("missing address")?.parse()?;
    let credentials = credentials::load(args.get(1).ok_or("missing credentials file")?)?;
    let songs = args
        .get(2)
        .ok_or("missing song ids")?
        .split(',')
        .map(str::parse)
        .collect::<Result<Vec<u64>, _>>()?;
    let mut album = None;
    let mut seconds = 20;
    // The values of the capture.
    let mut fields = [0, 1, 1];
    let mut play = true;
    let mut first = None;
    let mut wait = 0;
    let mut hop = i32::MAX;
    let mut retry = 0;
    let mut pause = 0;
    let mut again = None;
    for arg in args.iter().skip(3) {
        let (key, value) = arg.split_once('=').ok_or("expected key=value")?;
        let value: u64 = value.parse()?;
        match key {
            "album" => album = Some(value),
            "seconds" => seconds = value,
            "f4" => fields[0] = value,
            "f5" => fields[1] = value,
            "f6" => fields[2] = value,
            "ip" => play = value != 0,
            "start" => first = Some(i32::try_from(value)?),
            "wait" => wait = value,
            "hop" => hop = i32::try_from(value)?.max(1),
            "retry" => retry = value,
            "pause" => pause = value,
            "again" => again = Some(value),
            _ => return Err(format!("unknown key {key}").into()),
        }
    }

    let mut options = ClientOptions::default();
    options.connect_timeout = Some(options.timeout);
    options.timeout = ANSWER_LIMIT;
    let client = Client::connect(addr, &credentials, &options).await?;
    // Close also after a failed step.
    let result = probe(
        &client,
        &songs,
        album,
        fields,
        play,
        first.map(|offset| Start {
            offset,
            wait,
            hop,
            retry,
            pause,
            again: again.unwrap_or(pause),
        }),
        seconds,
    )
    .await;
    let closed = client.close().await;
    result?;
    closed?;
    Ok(())
}

/// Sends the commands, then prints the pushed states for `seconds`.
async fn probe(
    client: &Client,
    songs: &[u64],
    album: Option<u64>,
    fields: [u64; 3],
    play: bool,
    first: Option<Start>,
    seconds: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut messages = client.messages();
    let play = play && first.is_none();
    send(client, Command::PrepareForSetQueue, 1, None, None).await?;
    let queue = queue_data(songs, album, fields, play);
    send(client, Command::SetPlaybackQueue, 1, Some(queue), None).await?;
    if let Some(start) = first {
        let mut left = start.offset;
        let mut tries = 0;
        let mut wait = start.wait;
        while left > 0 {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            wait = start.pause;
            let step = left.min(start.hop);
            let command = Command::PlayItemInPlaybackQueue;
            if send(client, command, 0, None, Some(step)).await? {
                left -= step;
            } else if tries < start.retry {
                tries += 1;
                wait = start.again;
            } else {
                break;
            }
        }
        println!("=== start: {left} songs left, {tries} more tries");
        send(client, Command::Play, 0, None, None).await?;
    }

    println!("=== pushed states for {seconds} s");
    let start = tokio::time::Instant::now();
    let deadline = tokio::time::sleep(Duration::from_secs(seconds));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            () = &mut deadline => break,
            env = messages.recv() => match env {
                Ok(env) if env.is::<SetStateMessage>() => {
                    let msg: SetStateMessage = env.payload()?;
                    let bundle = msg
                        .player_path
                        .as_ref()
                        .and_then(|p| p.client.as_ref())
                        .and_then(|c| c.bundle_identifier.as_deref());
                    println!(
                        "{:.1} s: state {:?}, app {bundle:?}, queue location {:?}",
                        start.elapsed().as_secs_f64(),
                        msg.playback_state,
                        msg.playback_queue.as_ref().and_then(|q| q.location),
                    );
                    for item in msg.playback_queue.iter().flat_map(|q| &q.content_items) {
                        if let Some(meta) = &item.metadata {
                            println!(
                                "  item {:?}: {:?} - {:?} ({:?})",
                                item.identifier,
                                meta.track_artist_name,
                                meta.title,
                                meta.album_name,
                            );
                        }
                    }
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            },
        }
    }
    Ok(())
}
