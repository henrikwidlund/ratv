//! Keyed archives: now playing, Siri status and the text field in Companion
//! events and in the `_tiStart` answer, the text edits that the library
//! builds, and the info dictionary in MRP metadata.
#![no_main]

mod text_payload;

use bytes::{Bytes, BytesMut};
use libfuzzer_sys::fuzz_target;
use ratv_codec::bplist;
use ratv_codec::opack::Encoder;
use ratv_companion::message::{Event, Message};
use ratv_companion::now_playing::NowPlaying;
use ratv_companion::text_input::{self, TextEdit, TextPayload};
use ratv_mrp::proto::{
    ContentItem, ContentItemMetadata, NowPlayingClient, PlaybackQueue, PlayerPath,
    SetNowPlayingClientMessage, SetStateMessage, UpdateContentItemMessage,
};
use ratv_mrp::{NowPlayingState, Payload, frames};

/// Applies `payload` to `state` as one MRP message.
fn apply<P: Payload>(state: &mut NowPlayingState, payload: &P) {
    let mut out = BytesMut::new();
    ratv_mrp::encode(payload, ratv_mrp::Header::default(), &mut out);
    for env in frames(out.freeze()) {
        state.apply(&env.unwrap()).unwrap();
    }
}

/// Reads `data` as the info dictionary of the current MRP item.
fn mrp_info(data: &[u8]) {
    let player_path = Some(PlayerPath {
        client: Some(NowPlayingClient {
            bundle_identifier: Some("app".into()),
            ..Default::default()
        }),
        ..Default::default()
    });
    let item = |title: &str| ContentItem {
        identifier: Some("item".into()),
        metadata: Some(ContentItemMetadata {
            title: Some(title.into()),
            now_playing_info_data: Some(Bytes::copy_from_slice(data)),
            ..Default::default()
        }),
        ..Default::default()
    };
    let mut state = NowPlayingState::new();
    apply(
        &mut state,
        &SetNowPlayingClientMessage {
            client: player_path.as_ref().and_then(|p| p.client.clone()),
        },
    );
    apply(
        &mut state,
        &SetStateMessage {
            player_path: player_path.clone(),
            playback_queue: Some(PlaybackQueue {
                location: Some(0),
                content_items: vec![item("a")],
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let first = state.now_playing();
    assert_eq!(first.title.as_deref(), Some("a"));
    // An update with the same dictionary changes only the title.
    apply(
        &mut state,
        &UpdateContentItemMessage {
            content_items: vec![item("b")],
            player_path,
        },
    );
    let second = state.now_playing();
    assert_eq!(second.title.as_deref(), Some("b"));
    assert_eq!(second.season, first.season);
    assert_eq!(second.episode, first.episode);
    assert_eq!(second.subtitle, first.subtitle);
    assert_eq!(second.genre, first.genre);
    assert_eq!(second.content_rating, first.content_rating);
}

fn event(id: &str, key: &str, data: &[u8], list: bool) -> Vec<u8> {
    let mut out = Vec::new();
    Encoder::new(&mut out).dict(3, |e| {
        e.str("_i").str(id);
        // Event.
        e.str("_t").int(1);
        e.str("_c").dict(1, |e| {
            e.str(key);
            if list {
                e.array(1, |e| {
                    e.data(data);
                });
            } else {
                e.data(data);
            }
        });
    });
    out
}

/// Reads `data` as `_tiD` of a `_tiStart` answer, or of a `_tiC` event of
/// the device, with `version` in `_tiV` if given.
fn text_payload(
    answer: bool,
    version: Option<i64>,
    data: &[u8],
) -> Result<Option<TextPayload>, ratv_companion::Error> {
    let mut raw = Vec::new();
    Encoder::new(&mut raw).dict(3, |e| {
        if answer {
            e.str("_x").int(1);
            // Response.
            e.str("_t").int(3);
        } else {
            e.str("_i").str("_tiC");
            // Event.
            e.str("_t").int(1);
        }
        e.str("_c").dict(1 + usize::from(version.is_some()), |e| {
            if let Some(version) = version {
                e.str("_tiV").int(version);
            }
            e.str("_tiD").data(data);
        });
    });
    let result = text_input::payload(&Message::decode(&raw).unwrap());
    if let Ok(Some(payload)) = &result {
        assert_eq!(payload.version, version);
        text_payload::check(payload, data.len());
    }
    result
}

/// Reads `data` as a text payload in each message and with each version.
fn text_payloads(data: &[u8]) {
    for answer in [true, false] {
        // Another version: the archive is not decoded, so there is no error.
        let other = text_payload(answer, Some(2), data).unwrap().unwrap();
        assert_eq!(other.version, Some(2));
        // No version reads the same parts as version 1.
        let first = text_payload(answer, Some(1), data);
        let none = text_payload(answer, None, data);
        match (first, none) {
            (Ok(Some(first)), Ok(Some(none))) => {
                assert_eq!(first.uuid, none.uuid);
                assert_eq!(first.document, none.document);
                assert_eq!(first.traits, none.traits);
            }
            (Err(first), Err(none)) => assert_eq!(first, none),
            _ => panic!("the version changed the result"),
        }
    }
}

/// Value of `key` in the dictionary `parent` of a keyed archive.
fn member<'v, 'a>(
    objects: &'v [bplist::Value<'a>],
    parent: &'v bplist::Value<'a>,
    key: &str,
) -> Option<&'v bplist::Value<'a>> {
    bplist::resolve(objects, parent.get(key)?)
}

/// Builds text edits from `data` (count, revision, text) and reads each
/// archive back.
fn text_edits(data: &[u8]) {
    let (head, rest) = data
        .split_first_chunk::<12>()
        .map_or(([0; 12], data), |(head, rest)| (*head, rest));
    let delete = u32::from_le_bytes(head[..4].try_into().unwrap());
    let revision = i64::from_le_bytes(head[4..].try_into().unwrap());
    let insert = String::from_utf8_lossy(rest);
    // The revision as it is, 0, and with the sign bit set.
    for revision in [revision, 0, revision | i64::MIN] {
        let edit = TextEdit {
            delete,
            insert: &insert,
            revision,
        };
        let archive = text_input::edit_text(&[7; 16], &edit);
        let plist = bplist::decode(&archive).unwrap();
        let objects = plist.get("$objects").and_then(bplist::Value::as_array);
        let objects = objects.unwrap();
        let ops = member(objects, plist.get("$top").unwrap(), "textOperations").unwrap();
        let output = member(objects, ops, "keyboardOutput").unwrap();
        let text = member(objects, output, "insertionText").and_then(bplist::Value::as_str);
        assert_eq!(text.unwrap_or_default(), insert);
        assert_eq!(text.is_some(), !insert.is_empty());
        let count = member(objects, output, "deletionCount").and_then(bplist::Value::as_i64);
        assert_eq!(count.unwrap_or_default(), i64::from(delete));
        assert_eq!(count.is_some(), delete != 0);
        let written = member(objects, ops, "sourceRevision").and_then(bplist::Value::as_i64);
        assert_eq!(written.unwrap_or_default(), revision);
        assert_eq!(written.is_some(), revision != 0);
    }
}

fuzz_target!(|data: &[u8]| {
    let raw = event("NowPlayingInfo", "NowPlayingInfoKey", data, false);
    if let Ok(msg) = Message::decode(&raw) {
        let mut np = NowPlaying::default();
        let first = np.apply(&msg);
        // An event that cannot be read changes nothing.
        if first.is_err() {
            assert_eq!(np, NowPlaying::default());
        }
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
        // The Companion copy gives the same result as the MRP function.
        let ts = np.elapsed_timestamp.unwrap_or(0.0);
        for now in [0.0, 1e308, -1e308, f64::NAN, ts, ts - 1.0] {
            assert_eq!(
                np.position(now),
                ratv_mrp::position(np.elapsed, np.elapsed_timestamp, np.rate, np.duration, now)
            );
        }
        // Numbers that are not finite are dropped, so the same event again
        // is no change.
        assert!(np.rate.is_none_or(f32::is_finite));
        for v in [np.duration, np.elapsed, np.elapsed_timestamp] {
            assert!(v.is_none_or(f64::is_finite));
        }
        assert_eq!(np.apply(&msg), first.map(|_| false));
    }
    // Any field values, also the NaN and infinite values that `apply` drops,
    // and subnormal values. The first byte says which fields are set.
    if let Some((&set, rest)) = data.split_first()
        && let Some(bytes) = rest.first_chunk::<36>()
    {
        let f64_at = |i: usize| f64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        let some = |bit: u8, v: f64| (set & bit != 0).then_some(v);
        let mut np = NowPlaying::default();
        np.elapsed = some(1, f64_at(0));
        np.elapsed_timestamp = some(2, f64_at(8));
        np.duration = some(4, f64_at(16));
        np.rate = (set & 8 != 0).then(|| f32::from_le_bytes(bytes[24..28].try_into().unwrap()));
        let now = f64_at(28);
        // The Companion copy gives the same result as the MRP function. The
        // results are never `Some(NaN)`.
        let position = np.position(now);
        assert_eq!(
            position,
            ratv_mrp::position(np.elapsed, np.elapsed_timestamp, np.rate, np.duration, now)
        );
        // `None` without a finite `elapsed` or a finite `now`. Else finite, not
        // below 0 and not above a duration greater than 0.
        if !now.is_finite() || !np.elapsed.is_some_and(f64::is_finite) {
            assert_eq!(position, None);
        }
        let max = np
            .duration
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(f64::INFINITY);
        assert!(position.is_none_or(|p| p.is_finite() && (0.0..=max).contains(&p)));
        // A time before the timestamp does not move the position back.
        if let Some(ts) = np.elapsed_timestamp.filter(|ts| ts.is_finite()) {
            assert_eq!(np.position(ts - 1.0), np.position(ts));
            if now.is_finite() && now < ts {
                assert_eq!(position, np.position(ts));
            }
        }
        // Without a finite timestamp and rate, the result is `elapsed`.
        if !np.elapsed_timestamp.is_some_and(f64::is_finite) || !np.rate.is_some_and(f32::is_finite)
        {
            assert_eq!(
                position,
                ratv_mrp::position(np.elapsed, None, None, np.duration, now)
            );
        }
        // A duration that is not finite, or not greater than 0, is no limit.
        // A duration of +inf gives the same result as no limit.
        if !np.duration.is_some_and(|d| d.is_finite() && d > 0.0) {
            assert_eq!(
                position,
                ratv_mrp::position(np.elapsed, np.elapsed_timestamp, np.rate, None, now)
            );
        }
    }
    let raw = event("SiriStatus", "deviceCapabilitiesV2", data, true);
    if let Ok(msg) = Message::decode(&raw) {
        let _ = Event::parse(&msg);
    }
    text_payloads(data);
    text_edits(data);
    mrp_info(data);
});
