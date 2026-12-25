//! MRP frames, envelopes, now-playing state and the field text for logs.
#![no_main]

use bytes::{Bytes, BytesMut};
use libfuzzer_sys::fuzz_target;
use ratv_mrp::proto::{
    Command, DeviceInfoMessage, NowPlayingClient, NowPlayingPlayer, Origin, PlayerPath,
    RemoveClientMessage, RemovePlayerMessage, SendCommandMessage,
};
use ratv_mrp::{
    ActivePlayer, ChapterJump, Envelope, Error, Fields, Header, MAX_PLAYER_PATH_LEN,
    NowPlayingState, PathPayload, Payload, PlaybackState, PlayerPathBytes, SubtitleState, UuidText,
    VolumeCapabilities, VolumeState, artwork, encode, frames, messages, own_output_uid,
    try_encode_with_path,
};

/// Largest kept client or player message.
const MAX_KEPT_LEN: usize = 4096;

/// Encodes `msg` and reads it back.
fn envelope<P: Payload>(msg: &P) -> Envelope {
    let mut out = BytesMut::new();
    encode(msg, Header::default(), &mut out);
    frames(out.freeze()).next().unwrap().unwrap()
}

/// Encoded length of the one message field of `wrapper`, which has a field
/// number below 16 and is the only field that is set. 0 for no field.
fn field_len(wrapper: usize) -> usize {
    // A key of one byte, the length as a varint, then the message.
    (1..=5)
        .filter_map(|prefix| wrapper.checked_sub(1 + prefix))
        .find(|&len| wrapper == 1 + varint_len(len) + len)
        .unwrap_or(0)
}

fn varint_len(value: usize) -> usize {
    (usize::BITS - value.max(1).leading_zeros()).div_ceil(7) as usize
}

fn client_len(client: &NowPlayingClient) -> usize {
    let wrapper = RemoveClientMessage {
        client: Some(client.clone()),
    };
    field_len(envelope(&wrapper).payload_bytes().map_or(0, Bytes::len))
}

fn path_len(path: &PlayerPath) -> usize {
    let wrapper = RemovePlayerMessage {
        player_path: Some(path.clone()),
    };
    field_len(envelope(&wrapper).payload_bytes().map_or(0, Bytes::len))
}

fn player_len(player: &NowPlayingPlayer) -> usize {
    let path = PlayerPath {
        player: Some(player.clone()),
        ..Default::default()
    };
    field_len(path_len(&path))
}

/// The rules of the kept client and player messages.
fn check_kept(active: ActivePlayer<'_>) {
    let c = active.client;
    assert!(c.bundle_identifier.is_some());
    assert!(c.now_playing_visibility.is_none() && c.is_empty_deprecated.is_none());
    assert!(c.process_identifier.is_none_or(|p| p > 0));
    assert!(c.process_user_identifier != Some(0));
    let cut = NowPlayingClient {
        bundle_identifier: c.bundle_identifier.clone(),
        display_name: c.display_name.clone(),
        ..Default::default()
    };
    assert!(client_len(c) <= MAX_KEPT_LEN || *c == cut);
    if let Some(p) = active.player {
        assert!(p.identifier.is_some());
        assert!(p.is_default_player.is_none() && p.audio_session_type != Some(0));
        let cut = NowPlayingPlayer {
            identifier: p.identifier.clone(),
            ..Default::default()
        };
        assert!(player_len(p) <= MAX_KEPT_LEN || *p == cut);
    }
}

/// `msg` with `bytes` appended decodes to `msg` with the path set.
fn check_appended<P: PathPayload>(msg: &P, bytes: &PlayerPathBytes, with_path: &P) {
    let mut out = BytesMut::new();
    try_encode_with_path(msg, Header::default(), Some(bytes), usize::MAX, &mut out).unwrap();
    let mut it = frames(out.freeze());
    let decoded: P = it.next().unwrap().unwrap().payload().unwrap();
    assert!(it.next().is_none());
    // Compared as bytes: a number that is not finite is not equal to itself.
    assert_eq!(
        envelope(&decoded).payload_bytes(),
        envelope(with_path).payload_bytes()
    );
}

/// The encoded path of the active player, with a fixed origin.
fn path_bytes(state: &NowPlayingState) -> Option<PlayerPathBytes> {
    PlayerPathBytes::new("", 0, state.active_player()?)
}

/// The encoded path of the active player, with a name and an identifier
/// from the input.
fn check_path(active: ActivePlayer<'_>, name: &str, identifier: i32) {
    let path = PlayerPath {
        origin: Some(Origin {
            r#type: Some(2),
            display_name: Some(name.to_owned()),
            identifier: Some(identifier),
            ..Default::default()
        }),
        client: Some(active.client.clone()),
        player: active.player.cloned(),
    };
    let bytes = PlayerPathBytes::new(name, identifier, active);
    assert_eq!(bytes.is_none(), path_len(&path) > MAX_PLAYER_PATH_LEN);
    let Some(bytes) = bytes else {
        return;
    };
    assert_eq!(bytes.as_bytes().len(), path_len(&path));
    let play = messages::command(Command::Play);
    let with_path = SendCommandMessage {
        player_path: Some(path.clone()),
        ..play.clone()
    };
    check_appended(&play, &bytes, &with_path);
    let request = messages::playback_queue_item();
    let mut with_path = request.clone();
    with_path.player_path = Some(path);
    check_appended(&request, &bytes, &with_path);
}

/// True if `text` has the form of a UUID: 36 characters, hex digits in
/// upper or lower case, and a hyphen at 8, 13, 18 and 23.
fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

fuzz_target!(|data: &[u8]| {
    let mut state = NowPlayingState::new();
    let mut volume = VolumeState::new();
    // The last device info that `apply` took.
    let mut info: Option<DeviceInfoMessage> = None;
    for env in frames(Bytes::copy_from_slice(data)) {
        let Ok(env) = env else {
            return;
        };
        let _ = artwork(&env);
        let _ = (
            env.kind(),
            env.identifier(),
            env.timestamp(),
            env.unique_identifier(),
        );
        // The UUID of the identifier is its text in upper case. Any other
        // identifier is no UUID.
        match env.identifier_uuid() {
            Some(bytes) => assert_eq!(
                Some(UuidText::new(bytes).as_str()),
                env.identifier().map(str::to_ascii_uppercase).as_deref()
            ),
            None => assert!(!env.identifier().is_some_and(is_uuid)),
        }
        // A device error comes with an error code that is not 0, and has
        // the code and the text of the header.
        let description = env.error_description().unwrap_or_default();
        match env.error() {
            Some(Error::Device {
                code,
                description: d,
            }) => {
                assert!(code != 0 && code == env.error_code() && d == description);
            }
            Some(e) => panic!("{e:?}"),
            None => assert_eq!(env.error_code(), 0),
        }
        let _ = env.payload_bytes().map(|b| Fields(b).to_string());
        let before = volume.volume().clone();
        if let Ok(changed) = volume.apply(&env) {
            // The return value says whether the volume changed.
            assert_eq!(changed, *volume.volume() != before);
            if env.is::<DeviceInfoMessage>() {
                info = env.payload().ok();
            }
            // Flags without `ABSOLUTE` mean no level, also for the own
            // output entry when the device is `outputs[0]`.
            let v = volume.volume();
            if v.capabilities
                .is_some_and(|c| !c.contains(VolumeCapabilities::ABSOLUTE))
            {
                assert!(v.level.is_none());
                let own_first = info.as_ref().is_some_and(|i| {
                    i.is_group_leader == Some(true)
                        && i.is_proxy_group_player != Some(true)
                        && own_output_uid(i).is_some()
                });
                if own_first {
                    assert!(v.outputs[0].volume.is_none());
                }
            }
            // Levels that are not finite are not taken, so the same message
            // again is no change. Other levels are limited to 0.0 to 1.0, and
            // -0.0 becomes 0.0.
            let v = volume.volume();
            let ok = |l: f32| (0.0..=1.0).contains(&l) && l.is_sign_positive();
            assert!(v.level.is_none_or(ok));
            assert!(v.outputs.iter().all(|o| o.volume.is_none_or(ok)));
            // Each UID is listed once.
            for (i, o) in v.outputs.iter().enumerate() {
                assert!(v.outputs[..i].iter().all(|p| p.uid != o.uid));
            }
            // The output list of a device info does not depend on the list
            // before it: a new state gives the same devices in the same order.
            // Volumes of devices that stay in the group are kept, so only the
            // UIDs and names are compared.
            if env.is::<DeviceInfoMessage>() {
                let mut fresh = VolumeState::new();
                assert!(fresh.apply(&env).is_ok());
                fn ids(o: &ratv_mrp::OutputDevice) -> (&str, &str) {
                    (&o.uid, &o.name)
                }
                let outputs = &fresh.volume().outputs;
                assert!(v.outputs.iter().map(ids).eq(outputs.iter().map(ids)));
                assert_eq!(volume.output_device_uid(), fresh.output_device_uid());
            }
            assert!(!volume.apply(&env).unwrap());
        }
        let path_before = (path_bytes(&state), state.active_player_version());
        if state.apply(&env).is_ok() {
            // A change of the active player changes the version.
            if path_bytes(&state) != path_before.0 {
                assert_ne!(state.active_player_version(), path_before.1);
            }
            // The active player exists exactly when an app is active. A
            // player without an item is of that app.
            let active = state.active_player();
            assert_eq!(active.is_none(), state.active_app().is_none());
            if let Some(active) = active {
                assert_eq!(
                    active.client.bundle_identifier.as_deref(),
                    state.active_app()
                );
                assert!(
                    state
                        .player_without_item()
                        .is_none_or(|p| Some(p.bundle_id) == state.active_app())
                );
                check_kept(active);
                check_path(active, env.identifier().unwrap_or_default(), env.kind());
            }
            let np = state.now_playing();
            // Numbers that are not finite are dropped, so the value is equal
            // to itself, and a publish of the same data is no change.
            assert_eq!(np, np.clone());
            // A position that is not finite is `None`, also for extreme times.
            // Also not below 0 or above a duration greater than 0.
            let max = np.duration.filter(|d| *d > 0.0).unwrap_or(f64::MAX);
            for now in [0.0, 1e308, -1e308, f64::NAN] {
                assert!(
                    np.position(now)
                        .is_none_or(|p| p.is_finite() && (0.0..=max).contains(&p))
                );
            }
            // A time before the timestamp does not move the position back.
            if let Some(ts) = np.elapsed_timestamp {
                assert_eq!(np.position(ts - 1.0), np.position(ts));
            }
            assert!(np.rate.is_none_or(f32::is_finite));
            // The skip interval fits in the 32-bit float of the skip command.
            for forward in [true, false] {
                let s = np.skip_interval(forward);
                assert!((f64::from(f32::MIN_POSITIVE)..=f64::from(f32::MAX)).contains(&s));
            }
            let subtitles = &np.subtitle_languages;
            assert!(
                np.audio_language_index()
                    .is_none_or(|i| i < np.audio_languages.len())
            );
            assert!(
                np.subtitle_language_index()
                    .is_none_or(|i| i < subtitles.len())
            );
            assert!(np.subtitle_state().is_none() || !subtitles.is_empty());
            // Automatic subtitles are reported also when the list has no
            // automatic entry. The index finds only a listed entry.
            if np.subtitles_auto() && !subtitles.is_empty() {
                assert_eq!(np.subtitle_state(), Some(SubtitleState::Auto));
            }
            if np.subtitles_auto() {
                assert_eq!(
                    np.subtitle_language_index().is_some(),
                    subtitles.iter().any(|o| o.is_auto())
                );
            }
            // The next chapter start is the first start after the current chapter.
            let first_start = |from: usize| np.chapters[from..].iter().find_map(|c| c.start);
            for p in [-5.0, 0.0, 59.5, 1e9] {
                let next = first_start(np.chapter_index(p).map_or(0, |i| i + 1));
                assert_eq!(next, np.next_chapter_start(p));
                // The previous chapter start is a start more than 3 s before `p`.
                let starts = || np.chapters.iter().filter_map(|c| c.start);
                assert!(
                    np.previous_chapter_start(p)
                        .is_none_or(|s| s < p - 3.0 && starts().any(|c| c == s))
                );
            }
            // A chapter check is true exactly when the chapter call has a
            // target: the command if the app supports it, else a chapter start
            // after the position for next and before it for previous, or 0
            // for previous when the first start is not more than 3 s before
            // the position.
            let starts = || np.chapters.iter().filter_map(|c| c.start);
            for now in [0.0, 1e9, f64::NAN, np.elapsed_timestamp.unwrap_or(0.0)] {
                let pos = np.position(now);
                for (next, command) in [
                    (true, Command::NextChapter),
                    (false, Command::PreviousChapter),
                ] {
                    let (jump, can) = if next {
                        (np.next_chapter_jump(now), np.can_next_chapter(now))
                    } else {
                        (np.previous_chapter_jump(now), np.can_previous_chapter(now))
                    };
                    assert_eq!(can, jump.is_some());
                    if np.supports(command) {
                        assert_eq!(jump, Some(ChapterJump::Command));
                        continue;
                    }
                    let Some(jump) = jump else {
                        // No target: no start after the position for next,
                        // no chapters for previous, or no position.
                        assert!(pos.is_none_or(|p| if next {
                            !starts().any(|c| c > p + 1.0)
                        } else {
                            np.chapters.is_empty()
                        }));
                        continue;
                    };
                    let ChapterJump::Seek(s) = jump else {
                        panic!("command not supported: {jump:?}")
                    };
                    let p = pos.unwrap();
                    if next {
                        assert!(s > p + 1.0 && starts().any(|c| c == s));
                    } else {
                        // Chapters can be out of order, and the search for
                        // the previous start stops at the first start that
                        // is not more than 3 s before the position.
                        let first_late = starts().next().is_none_or(|c| c >= p - 3.0);
                        assert!(
                            (s < p - 3.0 && starts().any(|c| c == s))
                                || (s == 0.0 && !np.chapters.is_empty() && first_late)
                        );
                    }
                }
            }
            let _ = np.artwork_mime_type();
            assert!(
                np.chapters
                    .iter()
                    .all(|c| c.duration.is_none_or(|d| d >= 0.0))
            );
            // Normal speeds: sorted, above 0 and up to 2.0, with 1.0.
            let speeds = np.playback_speeds();
            assert!(speeds.is_sorted());
            assert!(speeds.iter().all(|r| *r > 0.0 && *r <= 2.0));
            assert!(speeds.is_empty() || speeds.contains(&1.0));
            assert!(speeds.iter().all(|r| np.is_playback_speed(*r)));
            let enabled = np.supports(Command::ChangePlaybackRate);
            assert!(speeds.iter().all(|r| np.accepts_rate(*r) == enabled));
            assert!(np.supported_rates.iter().all(|&r| {
                np.listed_rate(r)
                    .map_or(!enabled, |l| enabled && (l - r).abs() < 0.01)
            }));
            // The rate to send is a listed rate, or 1.0 with other normal speeds,
            // and within 0.01 of the asked rate.
            let near = np
                .supported_rates
                .iter()
                .flat_map(|&r| [r - 0.005, r, r + 0.005]);
            let fixed = [0.0, 0.993, 1.0, 1.007, 1.5, 8.0, -8.0];
            for x in fixed.into_iter().chain(np.rate).chain(near) {
                let listed = np.listed_rate(x);
                assert!(enabled || listed.is_none());
                assert!(listed.is_none_or(|l| (np.supported_rates.contains(&l)
                    || (l == 1.0 && !speeds.is_empty()))
                    && (l - x).abs() < 0.01));
            }
            // Paused or stopped: rate 0. Playing: a normal speed.
            match np.state {
                Some(PlaybackState::Paused | PlaybackState::Stopped) => {
                    assert!(np.rate.is_none_or(|r| r == 0.0));
                }
                Some(PlaybackState::Playing) => {
                    assert!(np.rate.is_none_or(|r| r != 0.0 && np.is_playback_speed(r)));
                }
                _ => {}
            }
            for v in [np.duration, np.elapsed, np.elapsed_timestamp] {
                assert!(v.is_none_or(f64::is_finite));
            }
            for (w, h) in [(100, 100), (0, 0), (0, 100)] {
                let _ = np.artwork_url_sized(w, h);
            }
            let _ = (
                np.playback_speeds(),
                np.rate.map(|r| np.is_playback_speed(r)),
            );
            let _ = state.player_without_item();
            // The app in the snapshot is the active app. An item needs an
            // active app.
            let app = state.active_app();
            assert!(np.app.as_deref().is_none_or(|a| Some(a) == app));
            assert!(state.item_id().is_none() || app.is_some());
        }
    }
});
