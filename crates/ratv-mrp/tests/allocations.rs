//! Checks allocations on hot paths. A test fails if a change adds
//! allocations. The counter is per thread.

use std::hint::black_box;

use allocation_counter::measure;
use bytes::BytesMut;
use ratv_mrp::proto::{
    Command, CommandInfo, ContentItem, ContentItemMetadata, NowPlayingClient, NowPlayingInfo,
    PlaybackQueue, PlayerPath, SetNowPlayingClientMessage, SetStateMessage, SupportedCommands,
};
use ratv_mrp::{Envelope, NowPlayingState, Payload, PlaybackState, encode, frames};

fn set_state() -> SetStateMessage {
    SetStateMessage {
        now_playing_info: Some(NowPlayingInfo {
            artist: Some("Artist".into()),
            elapsed_time: Some(10.0),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn env<P: Payload>(msg: &P) -> Envelope {
    let mut out = BytesMut::new();
    encode(msg, None, &mut out);
    frames(out.freeze()).next().unwrap().unwrap()
}

#[test]
fn encode_into_used_buffer() {
    let msg = set_state();
    let mut out = BytesMut::new();
    // The first call sizes `out`.
    encode(&msg, None, &mut out);
    let info = measure(|| {
        out.clear();
        encode(black_box(&msg), None, &mut out);
    });
    assert_eq!(info.count_total, 0, "encode allocated {info:?}");
}

#[test]
fn frame_split() {
    let mut out = BytesMut::new();
    encode(&set_state(), None, &mut out);
    encode(&set_state(), Some("id"), &mut out);
    let bytes = out.freeze();
    // The first clone moves the buffer to shared storage.
    drop(bytes.clone());
    let info = measure(|| {
        for env in frames(black_box(bytes.clone())) {
            black_box(env.unwrap());
        }
    });
    assert_eq!(info.count_total, 0, "frame split allocated {info:?}");
}

#[test]
fn payload_decode() {
    let env = env(&set_state());
    // The first decode moves the buffer to shared storage.
    drop(env.payload::<SetStateMessage>());
    let info = measure(|| {
        black_box(env.payload::<SetStateMessage>().unwrap());
    });
    // The `artist` string.
    assert!(info.count_total <= 1, "payload decode allocated {info:?}");
}

#[test]
fn now_playing_state_update() {
    let client = || NowPlayingClient {
        bundle_identifier: Some("com.apple.TVMusic".into()),
        display_name: Some("Music".into()),
        ..Default::default()
    };
    let path = || PlayerPath {
        client: Some(client()),
        ..Default::default()
    };
    let playing = SetStateMessage {
        player_path: Some(path()),
        playback_state: Some(1),
        now_playing_info: Some(NowPlayingInfo {
            title: Some("Song".into()),
            playback_rate: Some(1.0),
            elapsed_time: Some(100.0),
            timestamp: Some(800_000_000.0),
            ..Default::default()
        }),
        playback_queue: Some(PlaybackQueue {
            location: Some(0),
            content_items: vec![ContentItem {
                identifier: Some("item-1".into()),
                metadata: Some(ContentItemMetadata {
                    duration: Some(240.0),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        }),
        supported_commands: Some(SupportedCommands {
            supported_commands: vec![
                CommandInfo {
                    command: Some(Command::Pause as i32),
                    enabled: Some(true),
                    ..Default::default()
                },
                CommandInfo {
                    command: Some(Command::ChangePlaybackRate as i32),
                    enabled: Some(true),
                    supported_rates: vec![-8.0, 8.0],
                    ..Default::default()
                },
            ],
        }),
        ..Default::default()
    };
    let paused = env(&SetStateMessage {
        player_path: Some(path()),
        playback_state: Some(2),
        now_playing_info: Some(NowPlayingInfo {
            title: Some("Song".into()),
            playback_rate: Some(0.0),
            elapsed_time: Some(110.0),
            timestamp: Some(800_000_010.0),
            ..Default::default()
        }),
        ..Default::default()
    });
    let mut state = NowPlayingState::new();
    state
        .apply(&env(&SetNowPlayingClientMessage {
            client: Some(client()),
        }))
        .unwrap();
    state.apply(&env(&playing)).unwrap();
    assert_eq!(state.now_playing().state, Some(PlaybackState::Playing));
    // The first decode moves the buffer to shared storage.
    drop(paused.payload::<SetStateMessage>());
    let info = measure(|| {
        black_box(state.apply(black_box(&paused)).unwrap());
    });
    // The bundle id and the display name in the player path, and the title.
    assert!(info.count_total <= 3, "state update allocated {info:?}");
    assert_eq!(state.now_playing().state, Some(PlaybackState::Paused));
    let mut np = None;
    let info = measure(|| np = Some(state.now_playing()));
    // The app, the app name, the title, the commands and the rates.
    assert!(info.count_total <= 5, "now playing allocated {info:?}");
    let np = np.unwrap();
    assert_eq!(np.title.as_deref(), Some("Song"));
    assert_eq!(np.supported_rates, [-8.0, 8.0]);
}
