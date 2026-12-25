//! Checks allocations on hot paths. A test fails if a change adds
//! allocations. The counter is per thread.

#![allow(clippy::unwrap_used)]

use std::hint::black_box;

use allocation_counter::measure;
use bytes::{Bytes, BytesMut};
use prost::Message as _;
use ratv_mrp::proto::{
    Command, CommandInfo, ContentItem, ContentItemMetadata, DeviceInfoMessage, LanguageOption,
    NowPlayingClient, NowPlayingInfo, NowPlayingPlayer, Origin, PlaybackQueue, PlayerPath,
    ProtocolMessage, SendCommandMessage, SetNowPlayingClientMessage, SetNowPlayingPlayerMessage,
    SetStateMessage, SupportedCommands, UpdateContentItemMessage, VolumeControlAvailabilityMessage,
    VolumeDidChangeMessage,
};
use ratv_mrp::{
    Envelope, Header, NowPlaying, NowPlayingState, Payload, PlaybackState, PlayerPathBytes,
    SubtitleState, UuidText, VolumeState, encode, frames, position, try_encode,
    try_encode_with_path,
};

const ID_BYTES: [u8; 16] = [0x1A; 16];
const ID_TEXT: &str = "1A1A1A1A-1A1A-1A1A-1A1A-1A1A1A1A1A1A";
const UNIQUE_TEXT: &str = "2B2B2B2B-2B2B-2B2B-2B2B-2B2B2B2B2B2B";

/// A header with both fields, as each request has.
const BOTH: Header<'static> = Header {
    identifier: Some(ID_TEXT),
    unique_identifier: Some(UNIQUE_TEXT),
};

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
    encode(msg, Header::default(), &mut out);
    frames(out.freeze()).next().unwrap().unwrap()
}

/// `msg` as a full message with the header fields of [`BOTH`].
fn reference(msg: &SetStateMessage) -> ProtocolMessage {
    ProtocolMessage {
        r#type: Some(SetStateMessage::TYPE),
        identifier: Some(ID_TEXT.into()),
        unique_identifier: Some(UNIQUE_TEXT.into()),
        set_state_message: Some(msg.clone()),
        ..Default::default()
    }
}

#[test]
fn encode_into_used_buffer() {
    let msg = set_state();
    let mut out = BytesMut::new();
    // The first call sizes `out`.
    encode(&msg, BOTH, &mut out);
    out.clear();
    let info = measure(|| encode(black_box(&msg), black_box(BOTH), &mut out));
    assert_eq!(info.count_total, 0, "encode allocated {info:?}");
    let decoded = ProtocolMessage::decode_length_delimited(&out[..]).unwrap();
    assert_eq!(decoded, reference(&msg));
}

#[test]
fn try_encode_into_used_buffer() {
    let msg = set_state();
    let mut out = BytesMut::new();
    try_encode(&msg, BOTH, usize::MAX, &mut out).unwrap();
    let len = out.len();
    // Room for a second copy, so the measured call does not grow `out`.
    out.reserve(len);
    let info = measure(|| {
        try_encode(black_box(&msg), black_box(BOTH), len, &mut out).unwrap();
    });
    assert_eq!(info.count_total, 0, "try_encode allocated {info:?}");
    // The measured call wrote the same bytes after the first copy.
    assert_eq!(out.len(), 2 * len);
    assert_eq!(&out[len..], &out[..len]);
    let decoded = ProtocolMessage::decode_length_delimited(&out[len..]).unwrap();
    assert_eq!(decoded, reference(&msg));
}

#[test]
fn uuid_text() {
    let mut text = None;
    let info = measure(|| text = Some(UuidText::new(black_box(ID_BYTES))));
    assert_eq!(info.count_total, 0, "UuidText allocated {info:?}");
    assert_eq!(text.unwrap().as_str(), ID_TEXT);
}

#[test]
fn frame_split() {
    let mut out = BytesMut::new();
    encode(&set_state(), Header::default(), &mut out);
    encode(&set_state(), BOTH, &mut out);
    let bytes = out.freeze();
    // The first clone moves the buffer to shared storage.
    drop(bytes.clone());
    // The UUID of the identifier of each frame. Room for more frames than
    // expected, so a push in the measured call does not allocate.
    let mut ids = Vec::with_capacity(4);
    let info = measure(|| {
        for env in frames(black_box(bytes.clone())) {
            ids.push(env.unwrap().identifier_uuid());
        }
    });
    assert_eq!(info.count_total, 0, "frame split allocated {info:?}");
    assert_eq!(ids, [None, Some(ID_BYTES)]);
}

#[test]
fn payload_decode() {
    let env = env(&set_state());
    // The first decode moves the buffer to shared storage.
    drop(env.payload::<SetStateMessage>());
    let mut msg = None;
    let info = measure(|| msg = Some(env.payload::<SetStateMessage>().unwrap()));
    // The `artist` string.
    assert!(info.count_total <= 1, "payload decode allocated {info:?}");
    assert_eq!(msg, Some(set_state()));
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

/// A client and a player with more fields than the state reads, and the
/// state after the device named them as the active player.
fn active_state() -> (NowPlayingClient, NowPlayingPlayer, NowPlayingState) {
    let client = NowPlayingClient {
        process_identifier: Some(42),
        bundle_identifier: Some("com.apple.TVMusic".into()),
        display_name: Some("Music".into()),
        icon_url: Some("https://example.com/icon.png".into()),
        ..Default::default()
    };
    let player = NowPlayingPlayer {
        identifier: Some("player-1".into()),
        display_name: Some("Player".into()),
        ..Default::default()
    };
    let mut state = NowPlayingState::new();
    state
        .apply(&env(&SetNowPlayingClientMessage {
            client: Some(client.clone()),
        }))
        .unwrap();
    state
        .apply(&env(&SetNowPlayingPlayerMessage {
            player_path: Some(PlayerPath {
                client: Some(client.clone()),
                player: Some(player.clone()),
                ..Default::default()
            }),
        }))
        .unwrap();
    (client, player, state)
}

#[test]
fn state_update_with_kept_client_and_player() {
    let (client, player, mut state) = active_state();
    let update = env(&SetStateMessage {
        player_path: Some(PlayerPath {
            client: Some(client.clone()),
            player: Some(player.clone()),
            ..Default::default()
        }),
        playback_state: Some(1),
        ..Default::default()
    });
    let version = state.active_player_version();
    assert_eq!(state.now_playing().state, None);
    // The first decode moves the buffer to shared storage.
    drop(update.payload::<SetStateMessage>());
    let mut decoded = None;
    let decode = measure(|| decoded = Some(update.payload::<SetStateMessage>().unwrap()));
    // The bundle id, the display name and the icon URL of the client, and
    // the identifier and the display name of the player.
    assert_eq!(decode.count_total, 5, "decode allocated {decode:?}");
    assert_eq!(decoded.and_then(|d| d.playback_state), Some(1));
    let apply = measure(|| {
        black_box(state.apply(black_box(&update)).unwrap());
    });
    // The merge of a client and a player that are kept adds nothing.
    assert_eq!(
        apply.count_total, decode.count_total,
        "state update allocated {apply:?}"
    );
    assert_eq!(state.now_playing().state, Some(PlaybackState::Playing));
    let active = state.active_player().unwrap();
    assert_eq!(active.client, &client);
    assert_eq!(active.player, Some(&player));
    assert_eq!(state.active_player_version(), version);
}

#[test]
fn encode_with_path_into_used_buffer() {
    let (client, player, state) = active_state();
    let path = PlayerPathBytes::new("TV", 0x4142_4344, state.active_player().unwrap()).unwrap();
    // A clone shares the bytes.
    let mut copy = None;
    let cloned = measure(|| copy = Some(black_box(path.clone())));
    assert_eq!(cloned.count_total, 0, "clone allocated {cloned:?}");
    assert_eq!(copy.as_ref(), Some(&path));
    let play = SendCommandMessage {
        command: Some(Command::Play as i32),
        ..Default::default()
    };
    let mut out = BytesMut::new();
    // The first call sizes `out`.
    try_encode_with_path(&play, BOTH, Some(&path), usize::MAX, &mut out).unwrap();
    out.clear();
    let info = measure(|| {
        try_encode_with_path(
            black_box(&play),
            BOTH,
            Some(black_box(&path)),
            usize::MAX,
            &mut out,
        )
        .unwrap();
    });
    assert_eq!(info.count_total, 0, "encode with path allocated {info:?}");
    let sent = frames(out.freeze()).next().unwrap().unwrap();
    assert_eq!(sent.identifier_uuid(), Some(ID_BYTES));
    let expected = SendCommandMessage {
        player_path: Some(PlayerPath {
            origin: Some(Origin {
                r#type: Some(2),
                display_name: Some("TV".into()),
                identifier: Some(0x4142_4344),
                ..Default::default()
            }),
            client: Some(client),
            player: Some(player),
        }),
        ..play
    };
    assert_eq!(sent.payload::<SendCommandMessage>().unwrap(), expected);
}

#[test]
fn item_with_known_info_data() {
    let client = || NowPlayingClient {
        bundle_identifier: Some("com.apple.TVMusic".into()),
        display_name: Some("Music".into()),
        ..Default::default()
    };
    let path = || PlayerPath {
        client: Some(client()),
        ..Default::default()
    };
    let item = |title: &str| ContentItem {
        identifier: Some("item-1".into()),
        metadata: Some(ContentItemMetadata {
            title: Some(title.into()),
            now_playing_info_data: Some(Bytes::from_static(b"info plist")),
            purchase_info_data: Some(Bytes::from_static(b"not read")),
            ..Default::default()
        }),
        ..Default::default()
    };
    let queue = |title: &str| {
        env(&SetStateMessage {
            player_path: Some(path()),
            playback_queue: Some(PlaybackQueue {
                location: Some(0),
                content_items: vec![item(title)],
                ..Default::default()
            }),
            ..Default::default()
        })
    };
    let update = |title: &str| {
        env(&UpdateContentItemMessage {
            player_path: Some(path()),
            content_items: vec![item(title)],
        })
    };
    let mut state = NowPlayingState::new();
    state
        .apply(&env(&SetNowPlayingClientMessage {
            client: Some(client()),
        }))
        .unwrap();
    state.apply(&queue("Song 1")).unwrap();
    // The first update sizes the merge buffer.
    state.apply(&update("Song 2")).unwrap();
    assert_eq!(state.now_playing().title.as_deref(), Some("Song 2"));
    let pushed = queue("Song 3");
    let updated = update("Song 4");
    // The first decode moves the buffer to shared storage.
    drop(pushed.payload::<SetStateMessage>());
    drop(updated.payload::<UpdateContentItemMessage>());
    let info = measure(|| {
        black_box(state.apply(black_box(&pushed)).unwrap());
    });
    // The bundle id and the display name in the player path, the item list,
    // the item id and the title. The info plist is known, so it is not copied.
    assert!(info.count_total <= 5, "queue allocated {info:?}");
    assert_eq!(state.now_playing().title.as_deref(), Some("Song 3"));
    let info = measure(|| {
        black_box(state.apply(black_box(&updated)).unwrap());
    });
    // As for the queue. The data that is not read is not copied.
    assert!(info.count_total <= 5, "item update allocated {info:?}");
    assert_eq!(state.now_playing().title.as_deref(), Some("Song 4"));
}

#[test]
fn now_playing_helpers() {
    let mut np = NowPlaying::default();
    np.elapsed = Some(10.0);
    np.elapsed_timestamp = Some(100.0);
    np.rate = Some(1.0);
    np.duration = Some(200.0);
    np.commands = vec![Command::Pause];
    np.subtitle_languages = vec![LanguageOption {
        identifier: Some("1".into()),
        ..Default::default()
    }];
    np.subtitle_language = np.subtitle_languages.first().cloned();
    let mut pos = None;
    let info = measure(|| {
        pos = position(
            black_box(np.elapsed),
            np.elapsed_timestamp,
            np.rate,
            np.duration,
            black_box(105.0),
        );
    });
    assert_eq!(info.count_total, 0, "position allocated {info:?}");
    assert_eq!(pos, Some(15.0));
    let info = measure(|| pos = np.position(black_box(106.0)));
    assert_eq!(info.count_total, 0, "position allocated {info:?}");
    assert_eq!(pos, Some(16.0));
    // 107 s after 2001-01-01.
    let at = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(978_307_307);
    let info = measure(|| pos = np.position_at(black_box(at)));
    assert_eq!(info.count_total, 0, "position_at allocated {info:?}");
    assert_eq!(pos, Some(17.0));
    let mut listed = None;
    let info = measure(|| listed = np.listed(black_box(Command::Pause)));
    assert_eq!(info.count_total, 0, "listed allocated {info:?}");
    assert_eq!(listed, Some(true));
    let mut subtitles = None;
    let info = measure(|| subtitles = np.subtitle_state());
    assert_eq!(info.count_total, 0, "subtitle state allocated {info:?}");
    assert_eq!(subtitles, Some(SubtitleState::Track(0)));
}

#[test]
fn same_device_info_again() {
    let member = |uid: &str, name: &str| DeviceInfoMessage {
        device_uid: Some(uid.into()),
        name: name.into(),
        ..Default::default()
    };
    let info = env(&DeviceInfoMessage {
        device_uid: Some("tv".into()),
        name: "Living Room".into(),
        is_group_leader: Some(true),
        grouped_devices: vec![member("hp1", "Kitchen"), member("hp2", "Bedroom")],
        ..Default::default()
    });
    let mut state = VolumeState::new();
    assert!(state.apply(&info).unwrap());
    let level = VolumeDidChangeMessage {
        volume: Some(0.6),
        output_device_uid: Some("hp1".into()),
        ..Default::default()
    };
    assert!(state.apply(&env(&level)).unwrap());
    let before = state.volume().clone();
    assert_eq!(before.outputs.len(), 3);
    assert_eq!(before.outputs[1].volume, Some(0.6));

    let mut decoded = None;
    let decode = measure(|| decoded = Some(info.payload::<DeviceInfoMessage>().unwrap()));
    assert!(decode.count_total >= 1, "decode allocated {decode:?}");
    assert_eq!(decoded.map(|d| d.name), Some("Living Room".into()));
    let mut changed = true;
    let apply = measure(|| changed = state.apply(black_box(&info)).unwrap());
    // The same device info changes nothing and allocates only for the decode.
    assert!(!changed);
    assert_eq!(*state.volume(), before);
    assert_eq!(state.output_device_uid(), Some("tv"));
    assert_eq!(
        apply.count_total, decode.count_total,
        "device info allocated {apply:?}"
    );
}

#[test]
fn flags_without_absolute() {
    let mut state = VolumeState::new();
    let info = DeviceInfoMessage {
        device_uid: Some("tv".into()),
        name: "Living Room".into(),
        is_group_leader: Some(true),
        ..Default::default()
    };
    assert!(state.apply(&env(&info)).unwrap());
    let level = VolumeDidChangeMessage {
        volume: Some(0.5),
        output_device_uid: Some("tv".into()),
        ..Default::default()
    };
    assert!(state.apply(&env(&level)).unwrap());
    assert_eq!(state.volume().level, Some(0.5));
    assert_eq!(state.volume().outputs[0].volume, Some(0.5));
    let flags = env(&VolumeControlAvailabilityMessage {
        volume_control_available: Some(true),
        volume_capabilities: Some(1),
    });
    // The first clone of the frame buffer allocates once, so it is done
    // before the counts.
    flags.payload::<VolumeControlAvailabilityMessage>().unwrap();

    let mut decoded = None;
    let decode = measure(|| {
        decoded = Some(flags.payload::<VolumeControlAvailabilityMessage>().unwrap());
    });
    assert_eq!(decoded.and_then(|d| d.volume_capabilities), Some(1));
    let mut changed = false;
    let apply = measure(|| changed = state.apply(black_box(&flags)).unwrap());
    // The level and the own output volume are cleared without an allocation.
    assert!(changed);
    assert_eq!(state.volume().level, None);
    assert_eq!(state.volume().outputs[0].volume, None);
    assert_eq!(
        apply.count_total, decode.count_total,
        "capability flags allocated {apply:?}"
    );
}
