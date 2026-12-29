//! Keyed archives: now playing, Siri status and the text field in Companion
//! events and in the `_tiStart` answer, the text edits that the library
//! builds, and the info dictionary in MRP metadata.
//!
//! The input is read as it is, and then two more times as the parts of keyed
//! archives (`check_built`, `check_media`): a short run does not find a whole
//! plist with `$top`, `$objects` and the member names. `check_built` builds
//! the text field archive and the Siri archive. `check_media` builds the now
//! playing archive and the info dictionary of MRP. Each archive has `$null`
//! as the first object and is encoded.
//!
//! Input of `check_built`. A byte that is missing counts as 0.
//!
//! - byte 0: the shape. Bit 0: each member is there and of the right type. Bit 1: `sessionUUID` is
//!   16 input bytes, else a data field. Bit 2: `version` is 1, else 4 input bytes. Bits 3 to 5: a
//!   number that makes one change to the text field archive, only with bit 0, see below.
//! - bytes 1 to 5: the picks, a little-endian number with 2 bits for each member, the lowest bits
//!   first. The members of the text field archive: `$top`, `$objects`, `sessionUUID`,
//!   `documentState`, `docSt`, `contextBeforeInput`, `contextAfterInput`, `documentTraits`,
//!   `prompt`, `title`, `tiTraits`, `flags`, `version`. Then those of the Siri archive: `$top`,
//!   `$objects`, `root`, `SVDAssistantEnabledCapabilityBacking`,
//!   `primitivesMap_AssistantEnabledCapability::supportStatus`, `supportStatus`.
//! - rest: the values. `sessionUUID`, then a text field for each of `contextBeforeInput`,
//!   `contextAfterInput`, `prompt` and `title`, then `flags` and `version` (4 bytes each,
//!   little-endian; no bytes for `version` with bit 2 of the shape), then `supportStatus` (one
//!   byte, modulo 4).
//!
//! A pick is one of: 0 not there, 1 the right type behind a UID that points
//! into `$objects`, 2 the right type in place, 3 another type (an integer,
//! or a text for a member that is a number). With bit 0 of the shape, 0
//! and 1 mean behind a UID, 2 and 3 mean in place. `$top`, `$objects` and
//! `supportStatus` have no UID form: for them it counts as in place.
//!
//! A field is one length byte `L` and then `L % 32` bytes, or fewer at the
//! end of the input. In a text field, bytes that are not UTF-8 are replaced.
//!
//! The number in the bits 3 to 5 of the shape of `check_built`:
//!
//! - 0: no change.
//! - 1: `prompt` is not there. The title is the value of `title`.
//! - 2: `prompt` is UID 0, which points to `$null`. The title is the value of `title`.
//! - 3: `prompt` and `title` are UID 0. No title.
//! - 4: `sessionUUID` is UID 0. No UUID.
//! - 5: `contextBeforeInput` is UID 0. The text before is empty.
//! - 6: `tiTraits` is UID 0. No secure value.
//! - 7: `version` is UID 0. The secure value uses the mask `SECURE_V1`.
//!
//! Input of `check_media`. A byte that is missing counts as 0.
//!
//! - byte 0: the shape. Bit 0: each member is there and of the right type. Bit 1: `playbackRate` is
//!   an integer of one signed input byte, else a real of 8 input bytes. Bit 2: `playerIdentifier`
//!   is a dictionary with `NS.string`. Bit 3: `imageData` is a dictionary with `NS.data`. Bit 4: a
//!   season or an episode is its decimal text, else an integer. Bit 5: the value of
//!   `captionsEnabled`. Bit 6: the MRP item has a season and an episode of its own. Bit 7: the MRP
//!   item has an episode title, a genre and a rating of its own.
//! - bytes 1 to 6: the picks, as in `check_built`. The members of the now playing archive: `$top`,
//!   `$objects`, `root`, `playbackState`, `playbackRate`, `captionsEnabled`, `playerIdentifier`,
//!   `imageData`, `metadata`, `title`, `bundleID`, `duration`, `timeOffset`, `timestamp`. Then
//!   those of the info dictionary: `$top`, `$objects`, `root`, the key `TVRAdditionalMetadata`, and
//!   under it the keys of the season, the episode, the episode title, the genre and the rating.
//! - rest: the values. `playbackState` (one byte), then a field for each of `playerIdentifier`,
//!   `imageData`, `title`, `bundleID`, the episode title, the genre and the rating, then the season
//!   and the episode (4 bytes each, little-endian), then `playbackRate`, then `duration`,
//!   `timeOffset` and `timestamp` (the bits of a real, 8 bytes each, little-endian).
//!
//! `root` and `TVRAdditionalMetadata` of the info dictionary are dictionaries
//! with the lists `NS.keys` and `NS.objects`. A pick of 0 leaves the key out
//! of both lists, and a pick of 1 puts the key and the value behind a UID. A
//! value inside `NS.string` or `NS.data` is behind a UID when its member is.
//!
//! With bit 0 of the shape, the readers must give the values that the target
//! put into the archives. A text of the info dictionary that is empty, a
//! season or an episode above the largest `i32`, a rate that is not finite as
//! `f32`, and a time that is not finite must give no value.
//!
//! For every input, a value of the MRP item itself must be kept. The series
//! name is the title of the item or not set, and it is set only with an
//! episode.
//!
//! After a now playing event that can be read, `check_media` applies the
//! event again with no `imageData`: only an event with metadata takes the
//! image away, and no other value changes.
#![no_main]

mod text_payload;

use std::borrow::Cow;

use bytes::{Bytes, BytesMut};
use libfuzzer_sys::fuzz_target;
use ratv_codec::bplist;
use ratv_codec::opack::Encoder;
use ratv_companion::message::{Event, Message};
use ratv_companion::now_playing::{NowPlaying, PlaybackState};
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

/// Season of an MRP item that has a season and an episode of its own.
const OWN_SEASON: i32 = 3;

/// Episode of an MRP item that has a season and an episode of its own.
const OWN_EPISODE: i32 = 2;

/// Episode title, genre and rating of an MRP item that has texts of its own.
const OWN_TEXT: &str = "x";

/// Reads `data` as the info dictionary of the current MRP item. With
/// `own_numbers`, the item has a season and an episode of its own. With
/// `own_texts`, it has an episode title, a genre and a rating of its own.
/// Returns what plays after the first message with the item.
fn mrp_info(data: &[u8], own_numbers: bool, own_texts: bool) -> ratv_mrp::NowPlaying {
    let player_path = Some(PlayerPath {
        client: Some(NowPlayingClient {
            bundle_identifier: Some("app".into()),
            ..Default::default()
        }),
        ..Default::default()
    });
    let info = Bytes::copy_from_slice(data);
    let item = |title: &str| ContentItem {
        identifier: Some("item".into()),
        metadata: Some(ContentItemMetadata {
            title: Some(title.into()),
            now_playing_info_data: Some(info.clone()),
            season_number: own_numbers.then_some(OWN_SEASON),
            episode_number: own_numbers.then_some(OWN_EPISODE),
            subtitle: own_texts.then(|| OWN_TEXT.into()),
            genre: own_texts.then(|| OWN_TEXT.into()),
            localized_content_rating: own_texts.then(|| OWN_TEXT.into()),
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
    // A value of the item itself is kept.
    if own_numbers {
        assert_eq!(first.season, Some(OWN_SEASON));
        assert_eq!(first.episode, Some(OWN_EPISODE));
    }
    if own_texts {
        for text in [&first.subtitle, &first.genre, &first.content_rating] {
            assert_eq!(text.as_deref(), Some(OWN_TEXT));
        }
    }
    // The series name is the title or not set. Only an item with an episode
    // has it.
    assert!(first.series_name.as_deref().is_none_or(|v| v == "a"));
    assert!(first.series_name.is_none() || first.episode.is_some());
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
    first
}

fn event(id: &str, key: &str, data: &[u8], list: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 64);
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

/// Mask of `secureTextEntry` in `flags` of `tiTraits`, as in `text_input.rs`.
const SECURE: i64 = 0x0100_0000;

/// Mask of `secureTextEntry` when `version` of `tiTraits` is 1 or not set,
/// as in `text_input.rs`.
const SECURE_V1: i64 = 0x0020_0000;

/// How a member is put into its parent.
#[derive(Clone, Copy)]
enum Pick {
    /// Not there.
    Absent,
    /// The right type behind a UID that points into `$objects`.
    Uid,
    /// The right type in place.
    InPlace,
    /// Another type.
    Other,
    /// UID 0, which points to `$null`.
    Null,
}

/// Takes the next pick from the lowest 2 bits of `bits`. With `exact`, each
/// pick is the right type.
fn next_pick(bits: &mut u64, exact: bool) -> Pick {
    let pick = *bits & 3;
    *bits >>= 2;
    match (exact, pick) {
        (true, 0 | 1) | (false, 1) => Pick::Uid,
        (true, _) | (false, 2) => Pick::InPlace,
        (false, 0) => Pick::Absent,
        (false, _) => Pick::Other,
    }
}

/// Takes `N` bytes from the start of `data`. A byte that is missing counts
/// as 0.
fn take<const N: usize>(data: &mut &[u8]) -> [u8; N] {
    let mut out = [0; N];
    let (head, rest) = data.split_at(N.min(data.len()));
    out[..head.len()].copy_from_slice(head);
    *data = rest;
    out
}

/// Takes one field from the start of `data`: a length byte `L`, then `L % 32`
/// bytes, or fewer at the end of `data`. Empty when `data` is empty.
fn field<'a>(data: &mut &'a [u8]) -> &'a [u8] {
    let Some((&len, rest)) = data.split_first() else {
        return &[];
    };
    let (field, rest) = rest.split_at(usize::from(len % 32).min(rest.len()));
    *data = rest;
    field
}

/// Builds a dictionary. Each member is a key, its pick and its value. A value
/// with `Pick::Uid` goes to the end of `objects`. Without `objects`,
/// `Pick::Uid` counts as `Pick::InPlace`.
fn dict<'a, const N: usize>(
    mut objects: Option<&mut Vec<bplist::Value<'a>>>,
    members: [(&'static str, Pick, bplist::Value<'a>); N],
) -> bplist::Value<'a> {
    use bplist::Value;
    let mut entries = Vec::with_capacity(N);
    for (key, pick, value) in members {
        let value = match (pick, &mut objects) {
            (Pick::Absent, _) => continue,
            (Pick::Null, _) => Value::Uid(0),
            (Pick::Uid, Some(objects)) => {
                objects.push(value);
                Value::Uid(objects.len() as u64 - 1)
            }
            (Pick::Uid | Pick::InPlace, _) => value,
            (Pick::Other, _) if matches!(value, Value::Int(_) | Value::Real(_)) => Value::from("x"),
            (Pick::Other, _) => Value::Int(1),
        };
        entries.push((Cow::Borrowed(key), value));
    }
    Value::Dict(entries)
}

/// Values of the members of a built text field archive.
struct TextValues<'a> {
    uuid: Cow<'a, [u8]>,
    before: Cow<'a, str>,
    after: Cow<'a, str>,
    prompt: Cow<'a, str>,
    title: Cow<'a, str>,
    flags: i64,
    version: i64,
}

/// Builds a text field archive as `text_input::payload` reads it.
fn text_archive(picks: [Pick; 13], values: &TextValues<'_>) -> Vec<u8> {
    use bplist::Value;
    let [
        top,
        objects_pick,
        uuid,
        state,
        texts,
        before,
        after,
        traits,
        prompt,
        title,
        ti,
        flags,
        version,
    ] = picks;
    let mut objects = vec![Value::from("$null")];
    let members = [
        ("contextBeforeInput", before, Value::from(&*values.before)),
        ("contextAfterInput", after, Value::from(&*values.after)),
    ];
    let members = [("docSt", texts, dict(Some(&mut objects), members))];
    let state_value = dict(Some(&mut objects), members);
    let members = [
        ("flags", flags, Value::Int(values.flags)),
        ("version", version, Value::Int(values.version)),
    ];
    let members = [
        ("prompt", prompt, Value::from(&*values.prompt)),
        ("title", title, Value::from(&*values.title)),
        ("tiTraits", ti, dict(Some(&mut objects), members)),
    ];
    let traits_value = dict(Some(&mut objects), members);
    let members = [
        ("sessionUUID", uuid, Value::from(&*values.uuid)),
        ("documentState", state, state_value),
        ("documentTraits", traits, traits_value),
    ];
    let top_value = dict(Some(&mut objects), members);
    let members = [
        ("$top", top, top_value),
        ("$objects", objects_pick, Value::Array(objects)),
    ];
    dict(None, members).encode()
}

/// Builds a Siri archive as the reader of the `SiriStatus` event reads it.
fn siri_archive(picks: [Pick; 6], status: i64) -> Vec<u8> {
    use bplist::Value;
    let [top, objects_pick, root, backing, map, status_pick] = picks;
    let mut objects = vec![Value::from("$null")];
    let map_value = dict(None, [("supportStatus", status_pick, Value::Int(status))]);
    let key = "primitivesMap_AssistantEnabledCapability::supportStatus";
    let backing_value = dict(Some(&mut objects), [(key, map, map_value)]);
    let key = "SVDAssistantEnabledCapabilityBacking";
    let root_value = dict(Some(&mut objects), [(key, backing, backing_value)]);
    let top_value = dict(Some(&mut objects), [("root", root, root_value)]);
    let members = [
        ("$top", top, top_value),
        ("$objects", objects_pick, Value::Array(objects)),
    ];
    dict(None, members).encode()
}

/// Reads `data` as the parts of a text field archive and of a Siri archive,
/// see the top of the file. Builds both and reads them back.
fn check_built(mut data: &[u8]) {
    let [shape] = take(&mut data);
    let exact = shape & 1 != 0;
    let [a, b, c, d, e] = take(&mut data);
    let mut bits = u64::from_le_bytes([a, b, c, d, e, 0, 0, 0]);
    let mut text_picks: [Pick; 13] = std::array::from_fn(|_| next_pick(&mut bits, exact));
    let siri_picks = std::array::from_fn(|_| next_pick(&mut bits, exact));
    // One change to the exact form, see the top of the file.
    let change = if exact { (shape >> 3) & 7 } else { 0 };
    {
        let [
            _,
            _,
            uuid,
            _,
            _,
            before,
            _,
            _,
            prompt,
            title,
            ti,
            _,
            version,
        ] = &mut text_picks;
        match change {
            1 => *prompt = Pick::Absent,
            2 => *prompt = Pick::Null,
            3 => [*prompt, *title] = [Pick::Null; 2],
            4 => *uuid = Pick::Null,
            5 => *before = Pick::Null,
            6 => *ti = Pick::Null,
            7 => *version = Pick::Null,
            _ => {}
        }
    }
    let values = TextValues {
        uuid: if shape & 2 != 0 {
            Cow::Owned(take::<16>(&mut data).to_vec())
        } else {
            Cow::Borrowed(field(&mut data))
        },
        before: String::from_utf8_lossy(field(&mut data)),
        after: String::from_utf8_lossy(field(&mut data)),
        prompt: String::from_utf8_lossy(field(&mut data)),
        title: String::from_utf8_lossy(field(&mut data)),
        flags: i64::from(u32::from_le_bytes(take(&mut data))),
        version: if shape & 4 != 0 {
            1
        } else {
            i64::from(u32::from_le_bytes(take(&mut data)))
        },
    };
    let [status] = take(&mut data);
    let status = i64::from(status % 4);

    let archive = text_archive(text_picks, &values);
    text_payloads(&archive);
    let payload = text_payload(true, Some(1), &archive).unwrap().unwrap();
    if exact {
        let uuid = (*values.uuid).try_into().ok();
        assert_eq!(payload.uuid, uuid.filter(|_| change != 4));
        let document = payload.document.as_ref().unwrap();
        let before = if change == 5 { "" } else { &*values.before };
        assert_eq!(document.before, before);
        assert_eq!(document.after, values.after);
        let traits = payload.traits.as_ref().unwrap();
        // `title` is used only when `prompt` is not set. An empty `prompt` is
        // set.
        let title = match change {
            1 | 2 => Some(&*values.title),
            3 => None,
            _ => Some(&*values.prompt),
        };
        assert_eq!(traits.title.as_deref(), title);
        let mask = if values.version == 1 || change == 7 {
            SECURE_V1
        } else {
            SECURE
        };
        let secure = (change != 6).then_some(values.flags & mask != 0);
        assert_eq!(traits.secure, secure);
    }

    let archive = siri_archive(siri_picks, status);
    let raw = event("SiriStatus", "deviceCapabilitiesV2", &archive, true);
    let parsed = Event::parse(&Message::decode(&raw).unwrap());
    if exact {
        let expected = match status {
            1 => Some(Event::SiriStatus { enabled: true }),
            2 => Some(Event::SiriStatus { enabled: false }),
            _ => None,
        };
        assert_eq!(parsed, expected);
    }
}

/// Values of the members of a built now playing archive.
struct PlayingValues<'a> {
    state: i64,
    rate: f64,
    /// `playbackRate` is an integer.
    rate_int: bool,
    captions: bool,
    player: Cow<'a, str>,
    /// `playerIdentifier` is a dictionary with `NS.string`.
    player_archived: bool,
    image: &'a [u8],
    /// `imageData` is a dictionary with `NS.data`.
    image_archived: bool,
    title: Cow<'a, str>,
    app: Cow<'a, str>,
    duration: f64,
    elapsed: f64,
    timestamp: f64,
}

/// Place of `imageData` in the picks of a now playing archive.
const IMAGE: usize = 7;

/// Place of `metadata` in the picks of a now playing archive.
const METADATA: usize = 8;

/// Builds a now playing archive as `NowPlaying::apply` reads it.
fn playing_archive(picks: [Pick; 14], values: &PlayingValues<'_>) -> Vec<u8> {
    use bplist::Value;
    let [
        top,
        objects_pick,
        root,
        state,
        rate,
        captions,
        player,
        image,
        metadata,
        title,
        app,
        duration,
        elapsed,
        timestamp,
    ] = picks;
    let mut objects = vec![Value::from("$null")];
    // The value inside an archived object is behind a UID when the object is.
    let inner = |pick| match pick {
        Pick::Uid => Pick::Uid,
        _ => Pick::InPlace,
    };
    let mut player_value = Value::from(&*values.player);
    if values.player_archived {
        let members = [("NS.string", inner(player), player_value)];
        player_value = dict(Some(&mut objects), members);
    }
    let mut image_value = Value::from(values.image);
    if values.image_archived {
        let members = [("NS.data", inner(image), image_value)];
        image_value = dict(Some(&mut objects), members);
    }
    let members = [
        ("title", title, Value::from(&*values.title)),
        ("bundleID", app, Value::from(&*values.app)),
        ("duration", duration, Value::Real(values.duration)),
        ("timeOffset", elapsed, Value::Real(values.elapsed)),
        ("timestamp", timestamp, Value::Real(values.timestamp)),
    ];
    let metadata_value = dict(Some(&mut objects), members);
    let rate_value = if values.rate_int {
        Value::Int(values.rate as i64)
    } else {
        Value::Real(values.rate)
    };
    let members = [
        ("playbackState", state, Value::Int(values.state)),
        ("playbackRate", rate, rate_value),
        ("captionsEnabled", captions, Value::Bool(values.captions)),
        ("playerIdentifier", player, player_value),
        ("imageData", image, image_value),
        ("metadata", metadata, metadata_value),
    ];
    let root_value = dict(Some(&mut objects), members);
    let top_value = dict(Some(&mut objects), [("root", root, root_value)]);
    let members = [
        ("$top", top, top_value),
        ("$objects", objects_pick, Value::Array(objects)),
    ];
    dict(None, members).encode()
}

/// Builds an archived `NSDictionary`: the lists `NS.keys` and `NS.objects`.
/// Each entry is a key, its pick and its value. With `Pick::Uid`, the key
/// and the value go to the end of `objects`. An entry with `Pick::Absent` or
/// `Pick::Null` is left out of both lists.
fn ns_dict<'a, const N: usize>(
    objects: &mut Vec<bplist::Value<'a>>,
    entries: [(&'static str, Pick, bplist::Value<'a>); N],
) -> bplist::Value<'a> {
    use bplist::Value;
    let mut keys = Vec::with_capacity(N);
    let mut values = Vec::with_capacity(N);
    for (key, pick, value) in entries {
        let value = match pick {
            Pick::Absent | Pick::Null => continue,
            Pick::Uid | Pick::InPlace => value,
            Pick::Other if matches!(value, Value::Int(_)) => Value::from("x"),
            Pick::Other => Value::Int(1),
        };
        for (list, value) in [(&mut keys, Value::from(key)), (&mut values, value)] {
            if matches!(pick, Pick::Uid) {
                objects.push(value);
                list.push(Value::Uid(objects.len() as u64 - 1));
            } else {
                list.push(value);
            }
        }
    }
    Value::Dict(vec![
        (Cow::Borrowed("NS.keys"), Value::Array(keys)),
        (Cow::Borrowed("NS.objects"), Value::Array(values)),
    ])
}

/// Values of the entries of a built info dictionary.
struct InfoValues<'a> {
    season: i64,
    episode: i64,
    /// The season and the episode are decimal texts.
    numbers_as_text: bool,
    subtitle: Cow<'a, str>,
    genre: Cow<'a, str>,
    rating: Cow<'a, str>,
}

/// Builds an info dictionary as the MRP state reads it.
fn info_archive(picks: [Pick; 9], values: &InfoValues<'_>) -> Vec<u8> {
    use bplist::Value;
    let [
        top,
        objects_pick,
        root,
        extra,
        season,
        episode,
        subtitle,
        genre,
        rating,
    ] = picks;
    let mut objects = vec![Value::from("$null")];
    let number = |n: i64| {
        if values.numbers_as_text {
            Value::from(n.to_string())
        } else {
            Value::Int(n)
        }
    };
    let entries = [
        (
            "avkt/com.apple.avkit.seasonNumber",
            season,
            number(values.season),
        ),
        (
            "avkt/com.apple.avkit.episodeNumber",
            episode,
            number(values.episode),
        ),
        (
            "mdta/com.apple.hls.episode-title",
            subtitle,
            Value::from(&*values.subtitle),
        ),
        (
            "mdta/com.apple.hls.genre",
            genre,
            Value::from(&*values.genre),
        ),
        (
            "mdta/com.apple.hls.rating-display-name",
            rating,
            Value::from(&*values.rating),
        ),
    ];
    let extra_value = ns_dict(&mut objects, entries);
    let entries = [("TVRAdditionalMetadata", extra, extra_value)];
    let root_value = ns_dict(&mut objects, entries);
    let top_value = dict(Some(&mut objects), [("root", root, root_value)]);
    let members = [
        ("$top", top, top_value),
        ("$objects", objects_pick, Value::Array(objects)),
    ];
    dict(None, members).encode()
}

/// Reads `data` as the parts of a now playing archive and of an info
/// dictionary, see the top of the file. Builds both and reads them back.
fn check_media(mut data: &[u8]) {
    let [shape] = take(&mut data);
    let exact = shape & 1 != 0;
    let [a, b, c, d, e, f] = take(&mut data);
    let mut bits = u64::from_le_bytes([a, b, c, d, e, f, 0, 0]);
    let mut playing_picks: [Pick; 14] = std::array::from_fn(|_| next_pick(&mut bits, exact));
    let info_picks = std::array::from_fn(|_| next_pick(&mut bits, exact));
    let [state] = take(&mut data);
    let player = String::from_utf8_lossy(field(&mut data));
    let image = field(&mut data);
    let title = String::from_utf8_lossy(field(&mut data));
    let app = String::from_utf8_lossy(field(&mut data));
    let info = InfoValues {
        subtitle: String::from_utf8_lossy(field(&mut data)),
        genre: String::from_utf8_lossy(field(&mut data)),
        rating: String::from_utf8_lossy(field(&mut data)),
        season: i64::from(u32::from_le_bytes(take(&mut data))),
        episode: i64::from(u32::from_le_bytes(take(&mut data))),
        numbers_as_text: shape & 16 != 0,
    };
    let rate_int = shape & 2 != 0;
    let playing = PlayingValues {
        state: i64::from(state),
        rate: if rate_int {
            f64::from(i8::from_le_bytes(take(&mut data)))
        } else {
            f64::from_le_bytes(take(&mut data))
        },
        rate_int,
        captions: shape & 32 != 0,
        player,
        player_archived: shape & 4 != 0,
        image,
        image_archived: shape & 8 != 0,
        title,
        app,
        duration: f64::from_le_bytes(take(&mut data)),
        elapsed: f64::from_le_bytes(take(&mut data)),
        timestamp: f64::from_le_bytes(take(&mut data)),
    };

    let np = check_now_playing(&playing_archive(playing_picks, &playing));
    if exact {
        let np = np.as_ref().unwrap();
        // A code that is not known is `Unknown`, which has the code 0.
        let code = if (1..=5).contains(&state) { state } else { 0 };
        assert_eq!(np.state.map(PlaybackState::code), Some(i32::from(code)));
        // A rate that is not finite as `f32` gives no value.
        let rate = playing.rate as f32;
        assert_eq!(np.rate, rate.is_finite().then_some(rate));
        assert_eq!(np.captions_enabled, Some(playing.captions));
        // A text or an image that is empty is a value.
        assert_eq!(np.player.as_deref(), Some(&*playing.player));
        assert_eq!(np.artwork.as_deref(), Some(playing.image));
        assert_eq!(np.title.as_deref(), Some(&*playing.title));
        assert_eq!(np.app.as_deref(), Some(&*playing.app));
        let finite = |v: f64| v.is_finite().then_some(v);
        assert_eq!(np.duration, finite(playing.duration));
        assert_eq!(np.elapsed, finite(playing.elapsed));
        assert_eq!(np.elapsed_timestamp, finite(playing.timestamp));
    }
    // The same event with no `imageData`. Only an event with metadata takes
    // the image away, and no other value changes.
    // The second event is not built after a first event that cannot be read.
    if let Some(mut np) = np {
        let had = np.artwork.is_some();
        let mut expected = np.clone();
        playing_picks[IMAGE] = Pick::Absent;
        let archive = playing_archive(playing_picks, &playing);
        let raw = event("NowPlayingInfo", "NowPlayingInfoKey", &archive, false);
        let changed = np.apply(&Message::decode(&raw).unwrap());
        // A member `metadata` of another type also counts as metadata.
        let taken = had && !matches!(playing_picks[METADATA], Pick::Absent);
        assert_eq!(changed, Ok(taken));
        if taken {
            expected.artwork = None;
        }
        assert_eq!(np, expected);
    }

    let (own_numbers, own_texts) = (shape & 64 != 0, shape & 128 != 0);
    let np = mrp_info(&info_archive(info_picks, &info), own_numbers, own_texts);
    if exact {
        // A value that the item does not have comes from the dictionary: a
        // number above the largest `i32` and a text that is empty give no
        // value.
        if !own_numbers {
            assert_eq!(np.season, i32::try_from(info.season).ok());
            assert_eq!(np.episode, i32::try_from(info.episode).ok());
        }
        if !own_texts {
            for (read, built) in [
                (&np.subtitle, &info.subtitle),
                (&np.genre, &info.genre),
                (&np.content_rating, &info.rating),
            ] {
                assert_eq!(read.as_deref(), Some(&**built).filter(|v| !v.is_empty()));
            }
        }
    }
}

/// Reads `data` as the archive of a now playing event. Returns what plays
/// after the event, or `None` if the event cannot be read.
fn check_now_playing(data: &[u8]) -> Option<NowPlaying> {
    let mut np = NowPlaying::default();
    let mut read = false;
    let raw = event("NowPlayingInfo", "NowPlayingInfoKey", data, false);
    if let Ok(msg) = Message::decode(&raw) {
        let first = np.apply(&msg);
        read = first.is_ok();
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
    read.then_some(np)
}

fuzz_target!(|data: &[u8]| {
    check_now_playing(data);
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
    mrp_info(data, false, false);
    check_built(data);
    check_media(data);
});
