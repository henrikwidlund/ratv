//! MRP frames, envelopes, now-playing state and the field text for logs.
//!
//! The input is read three times. First as the player path of a message
//! that makes an app and a player active (`check_active`): a short run does
//! not find a frame that does this. Then as the parts of such messages and a
//! list of frames for the state that they give (`check_built`). Then as a
//! list of frames for a new state (`check_frames`).
//!
//! The inputs of a short run are too small for a player path at the size
//! limit, so the target makes such paths itself (`check_long_paths`).
//!
//! `check_active` runs its checks only when the whole input is a player path,
//! and few inputs of a short run are one. So `check_built` checks the same
//! paths for the active player of its first messages, when bit 7 of the
//! length byte of the bundle id is set: the path with the bundle id as the
//! name of the origin, and the long paths.
//!
//! `check_built` reads the first byte as the shape, then four fields: the
//! bundle id, more client bytes, the player identifier and more player
//! bytes. A field is one length byte `L` and then `L % 32` bytes, or fewer
//! at the end of the input. With bit 6 come the bytes of the other client
//! fields. With bit 5 come two more fields: the identifier of a frame and
//! more state bytes. With bit 7 come the bytes of the device info and the
//! volume frames. The rest of the input is the list of frames. A shape byte
//! that is missing counts as 0.
//!
//! - bit 0: the path has a player.
//! - bit 1: the player has the identifier field.
//! - bit 2: a second message makes a kept message longer than the limit of 4096 bytes, so it is
//!   cut.
//! - bit 3: with bit 2, the kept message to cut. 0: the client. 1: the player.
//! - bit 4: a `SetNowPlayingClientMessage` for the client comes first.
//! - bit 5: a `SetStateMessage` that the target builds comes before the frames.
//! - bit 6: the client message has each field that is kept, and the `SetNowPlayingPlayerMessage` is
//!   applied two times.
//! - bit 7: a device info frame and volume frames that the target builds come before the frames.
//!
//! The client message is the bundle id as field 2 and then the more client
//! bytes as they are. The player message is the identifier as field 1, with
//! bit 1, and then the more player bytes as they are. So the input can add
//! each other field, a second bundle id or identifier, or bytes that are
//! not a message. A `SetNowPlayingPlayerMessage` with the two messages as
//! its path makes the app and the player active.
//!
//! With bit 6, the client message has more fields after the bundle id: a
//! process id and a user id (4 input bytes each, little-endian), then a
//! parent bundle id, a display name, an icon URL and one entry of the
//! bundle id list (a field each; bytes that are not UTF-8 are replaced),
//! then a tint color of four floats from the bits of 16 input bytes, so the
//! input can make a float that is not a number. An input byte that is
//! missing counts as 0. The `SetNowPlayingPlayerMessage` is then applied a
//! second time, if the first time passed. The same message again changes
//! nothing, so the version of the active player must stay the same.
//!
//! The second message of bit 2 is a `SetNowPlayingPlayerMessage` with the
//! same path and one more field of 4096 bytes. With bit 3 clear, the field
//! is an icon URL at the end of the client message. With bit 3 set, it is a
//! display name at the end of the player message, the client message holds
//! only the bundle id of the active app, and the step runs only when the
//! active player has a kept message. The kept message must then be the cut
//! form: a client with only the bundle id and the display name, a player
//! with only the identifier. The version of the active player must change
//! exactly when the kept message had more fields than the cut form.
//!
//! The frames are applied to the state that these messages give, also when
//! a message is not valid or no app is active. In the frame loop, the kept
//! messages and the path are checked only after a now playing message, and
//! a short run finds few frames that are one. So with bit 5 the first frame
//! is a `SetStateMessage` with the path of the
//! `SetNowPlayingPlayerMessage` as field 9 and then the more state bytes as
//! they are. The frame has the identifier field as its identifier, if the
//! field is not empty; bytes that are not UTF-8 are replaced.
//!
//! The volume checks of the frame loop need a device info with output
//! devices and then volume messages that name the same devices. A short run
//! finds few of them. So with bit 7 the target builds such frames. They come
//! after the `SetStateMessage` of bit 5 and before the frames of the input.
//! The target reads a byte `V`, a byte with the UID picks and one field:
//!
//! - bit 0 of `V`: the device leads the group.
//! - bit 1: the device is a proxy group player.
//! - bit 2: the device info has a device UID.
//! - bit 3: the device info has a cluster id.
//! - bits 4 to 5: the number of grouped devices, 0 to 3.
//! - bits 6 to 7: the number of volume frames, 0 to 3.
//!
//! A UID is one of four fixed texts, so the frames name the same devices.
//! The bits 0 to 1 of the pick byte are the index of the device UID, the
//! bits 2 to 3 of the cluster id and the bits 4 to 5 of the first grouped
//! device. Each next grouped device has the next index. The name of the
//! device is a fixed text, and the name of a grouped device is its UID. The
//! field is appended to the device info message as it is, so the input can
//! add each other field.
//!
//! Then comes each volume frame as a kind byte and 5 more bytes: a level as
//! the bits of a float (4 bytes) and a flag byte with the muted flag (bit
//! 0), the available flag (bit 1) and the capability flags (bits 2 to 7). A
//! message gets each of these values that it has a field for. Bit 6 of the
//! kind byte can leave the capabilities out.
//!
//! - bits 0 to 2 of the kind byte: the message. 0: `VolumeDidChangeMessage`. 1:
//!   `VolumeMutedDidChangeMessage`. 2: `VolumeControlAvailabilityMessage`. 3:
//!   `VolumeControlCapabilitiesDidChangeMessage`. 4: `UpdateOutputDeviceMessage` with one output
//!   device. 5: `GetVolumeControlCapabilitiesResultMessage`. 6: `GetVolumeResultMessage`. 7:
//!   `GetVolumeMutedResultMessage`.
//! - bits 3 to 4: the index of the UID of the message, or of its output device.
//! - bit 5: the message or its output device has the UID. The messages 2, 5, 6 and 7 have no UID
//!   field.
//! - bit 6, for `UpdateOutputDeviceMessage`: the output devices are in the cluster aware list, and
//!   a second output device with the same values and the next UID index comes after the first. For
//!   the messages 3 and 5: the message has no capabilities.
//! - bit 7: a second device info frame comes after this frame. It is built from the same `V` and
//!   pick byte, with the grouped devices in the other order and without the field.
//!
//! In the frame loop, the version of the active player must change when the
//! encoded path of the active player changes, and stay the same when the
//! path is there and the same.
#![no_main]

use bytes::{Bytes, BytesMut};
use libfuzzer_sys::fuzz_target;
use ratv_mrp::proto::{
    Command, DeviceInfoMessage, GetVolumeControlCapabilitiesResultMessage,
    GetVolumeMutedResultMessage, GetVolumeResultMessage, NowPlayingClient, NowPlayingPlayer,
    Origin, PlayerPath, RemoveClientMessage, RemovePlayerMessage, SendCommandMessage,
    SetNowPlayingClientMessage, SetNowPlayingPlayerMessage, SetStateMessage,
    UpdateOutputDeviceMessage, VolumeControlAvailabilityMessage,
    VolumeControlCapabilitiesDidChangeMessage, VolumeDidChangeMessage, VolumeMutedDidChangeMessage,
};
use ratv_mrp::{
    ActivePlayer, ChapterJump, Envelope, Error, Fields, Header, MAX_PLAYER_PATH_LEN,
    NowPlayingState, PathPayload, Payload, PlaybackState, PlayerPathBytes, SubtitleState, UuidText,
    VolumeCapabilities, VolumeState, artwork, encode, frames, messages, own_output_uid,
    try_encode_with_path,
};

/// Largest kept client or player message: `MAX_KEPT_LEN` of `ratv_mrp`, which is not public.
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
    assert!(client_len(c) <= MAX_KEPT_LEN || *c == cut_client(c));
    if let Some(p) = active.player {
        assert!(p.identifier.is_some());
        assert!(p.is_default_player.is_none() && p.audio_session_type != Some(0));
        assert!(player_len(p) <= MAX_KEPT_LEN || *p == cut_player(p));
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

/// The path message of the active player with the given origin.
fn player_path(active: ActivePlayer<'_>, name: &str, identifier: i32) -> PlayerPath {
    PlayerPath {
        origin: Some(Origin {
            r#type: Some(2),
            display_name: Some(name.to_owned()),
            identifier: Some(identifier),
            ..Default::default()
        }),
        client: Some(active.client.clone()),
        player: active.player.cloned(),
    }
}

/// Checks the path of the active player with two long names: the first one
/// puts the path at `MAX_PLAYER_PATH_LEN`, the second one above it.
fn check_long_paths(active: ActivePlayer<'_>) {
    let base = path_len(&player_path(active, "", 0));
    // A name of 128 bytes or more, up to the limit, adds its length and 2
    // bytes: both the length of the name and the length of the origin take
    // one more byte.
    let Some(len) = MAX_PLAYER_PATH_LEN.checked_sub(base + 2) else {
        return;
    };
    if len < 128 {
        return;
    }
    let name = "a".repeat(len + 1);
    for (long, over) in [(&name[..len], false), (&name[..], true)] {
        let path = path_len(&player_path(active, long, 0));
        assert_eq!(path, MAX_PLAYER_PATH_LEN + usize::from(over));
        check_path(active, long, 0);
    }
}

/// The encoded path of the active player with the given origin name and
/// identifier.
fn check_path(active: ActivePlayer<'_>, name: &str, identifier: i32) {
    let path = player_path(active, name, identifier);
    let bytes = PlayerPathBytes::new(name, identifier, active);
    let len = path_len(&path);
    assert_eq!(bytes.is_none(), len > MAX_PLAYER_PATH_LEN);
    let Some(bytes) = bytes else {
        return;
    };
    assert_eq!(bytes.as_bytes().len(), len);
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

/// Checks the path of the active player with a name from the input and an
/// identifier that takes 10 bytes, and then with the long names.
fn check_more_paths(active: ActivePlayer<'_>) {
    let name = active.client.bundle_identifier.as_deref();
    check_path(active, name.unwrap_or_default(), -1);
    check_long_paths(active);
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

/// Appends `value` as a protobuf varint.
fn put_varint(mut value: usize, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// Appends a protobuf field with a length: the key, the length and `bytes`.
fn put_field(field: u32, bytes: &[u8], out: &mut Vec<u8>) {
    put_varint((field as usize) << 3 | 2, out);
    put_varint(bytes.len(), out);
    out.extend_from_slice(bytes);
}

/// Appends a protobuf field with a varint value.
fn put_int(field: u32, value: u64, out: &mut Vec<u8>) {
    put_varint((field as usize) << 3, out);
    put_varint(value as usize, out);
}

/// Applies a message of type `P` that has `inner` as its field 1: the player
/// path of a `SetNowPlayingPlayerMessage`, the client of a
/// `SetNowPlayingClientMessage`. False if the frame or the message is not
/// valid.
fn apply_inner<P: Payload>(state: &mut NowPlayingState, inner: &[u8]) -> bool {
    let mut payload = Vec::with_capacity(inner.len() + 4);
    put_field(1, inner, &mut payload);
    let Some(Ok(env)) = frames(Bytes::from(frame_of::<P>("", &payload))).next() else {
        return false;
    };
    state.apply(&env).is_ok()
}

/// The frame of a message of type `P` with the encoded message `payload`.
/// The frame has `identifier` as its identifier if it is not empty.
fn frame_of<P: Payload>(identifier: &str, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::new();
    put_frame::<P>(identifier, payload, &mut frame);
    frame
}

/// Appends the frame of a message of type `P` with the encoded message
/// `payload`. The frame has `identifier` as its identifier if it is not
/// empty.
fn put_frame<P: Payload>(identifier: &str, payload: &[u8], out: &mut Vec<u8>) {
    // The length of a field with a length: the key, the length and the bytes.
    let with_len = |key: usize, len: usize| key + varint_len(len) + len;
    let identifier_len = if identifier.is_empty() {
        0
    } else {
        with_len(1, identifier.len())
    };
    let key_len = varint_len((P::FIELD as usize) << 3 | 2);
    let message_len = with_len(key_len, payload.len());
    // The key of the type field is one byte.
    let body = 1 + varint_len(P::TYPE as usize) + identifier_len + message_len;
    out.reserve(varint_len(body) + body);
    let start = out.len();
    put_varint(body, out);
    // Field 1 of the frame is the message type, a varint.
    out.push(0x08);
    put_varint(P::TYPE as usize, out);
    // Field 2 of the frame is the identifier.
    if !identifier.is_empty() {
        put_field(2, identifier.as_bytes(), out);
    }
    put_field(P::FIELD, payload, out);
    debug_assert_eq!(out.len() - start, varint_len(body) + body);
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

/// Takes `N` bytes from the start of `data`. A byte that is missing counts
/// as 0.
fn take<const N: usize>(data: &mut &[u8]) -> [u8; N] {
    let mut out = [0; N];
    let (head, rest) = data.split_at(N.min(data.len()));
    out[..head.len()].copy_from_slice(head);
    *data = rest;
    out
}

/// Appends each other field of a client message that is kept, with values
/// from the start of `data`, see the top of the file.
fn put_client_fields(data: &mut &[u8], client: &mut Vec<u8>) {
    // Field 1 of a client is the process id, field 4 is the user id. A
    // negative number is a varint of 64 bits.
    for number in [1, 4] {
        let value = i32::from_le_bytes(take(data));
        put_int(number, i64::from(value) as u64, client);
    }
    // The parent bundle id, the display name, the icon URL and one entry of
    // the bundle id list.
    for number in [3, 7, 10, 8] {
        let text = String::from_utf8_lossy(field(data));
        put_field(number, text.as_bytes(), client);
    }
    // Field 6 is the tint color: the fields 1 to 4, each a float of 4 bytes.
    let mut color = [0; 20];
    for (i, out) in (1u8..).zip(color.as_chunks_mut::<5>().0) {
        out[0] = i << 3 | 5;
        out[1..].copy_from_slice(&take::<4>(data));
    }
    put_field(6, &color, client);
}

/// The UID texts of the built device info and volume frames.
const UIDS: [&str; 4] = ["a", "b", "c", "d"];

/// The UID text with the index `pick % 4`.
fn uid(pick: u8) -> &'static [u8] {
    UIDS[usize::from(pick % 4)].as_bytes()
}

/// Appends a protobuf field with a float of 32 bits, given as its bytes.
fn put_float(field: u32, bytes: [u8; 4], out: &mut Vec<u8>) {
    put_varint((field as usize) << 3 | 5, out);
    out.extend_from_slice(&bytes);
}

/// A `DeviceInfoMessage` for the byte `v` and the pick byte `picks`, see the
/// top of the file. With `reverse`, the grouped devices are in the other
/// order.
fn device_info(v: u8, picks: u8, reverse: bool) -> Vec<u8> {
    let mut info = Vec::with_capacity(80);
    // Field 2 is the name, a required field of the message.
    put_field(2, b"tv", &mut info);
    // Field 29: the device leads the group. Field 24: it is a proxy group
    // player.
    if v & 1 != 0 {
        put_int(29, 1, &mut info);
    }
    if v & 2 != 0 {
        put_int(24, 1, &mut info);
    }
    // Field 19 is the device UID, field 35 is the cluster id.
    if v & 4 != 0 {
        put_field(19, uid(picks), &mut info);
    }
    if v & 8 != 0 {
        put_field(35, uid(picks >> 2), &mut info);
    }
    // Field 28 is a grouped device: a device info with a name and a device
    // UID.
    let count = v >> 4 & 3;
    let mut device = Vec::with_capacity(8);
    for i in 0..count {
        let id = uid((picks >> 4) + if reverse { count - 1 - i } else { i });
        device.clear();
        put_field(2, id, &mut device);
        put_field(19, id, &mut device);
        put_field(28, &device, &mut info);
    }
    info
}

/// Appends the frame of one volume message, see the top of the file: `kind`
/// is the kind byte, `level` is the level and `flags` is the flag byte.
fn put_volume_frame(kind: u8, level: [u8; 4], flags: u8, out: &mut Vec<u8>) {
    let muted = u64::from(flags & 1);
    let available = u64::from(flags >> 1 & 1);
    let capabilities = u64::from(flags >> 2);
    let has_uid = kind & 32 != 0;
    let bit6 = kind & 64 != 0;
    let pick = kind >> 3;
    // A `VolumeControlAvailabilityMessage`: field 1 is the available flag,
    // field 2 holds the capability flags. Both values are below 128, so each
    // is a varint of one byte.
    let caps = [1 << 3, flags >> 1 & 1, 2 << 3, flags >> 2];
    let mut msg = Vec::with_capacity(40);
    // Appends the UID as the field `field`, with bit 5.
    let put_uid = |field, msg: &mut Vec<u8>| {
        if has_uid {
            put_field(field, uid(pick), msg);
        }
    };
    match kind & 7 {
        0 => {
            // Field 1 is the level, field 3 is the UID.
            put_float(1, level, &mut msg);
            put_uid(3, &mut msg);
            put_frame::<VolumeDidChangeMessage>("", &msg, out);
        }
        1 => {
            // Field 1 is the muted flag, field 2 is the UID.
            put_int(1, muted, &mut msg);
            put_uid(2, &mut msg);
            put_frame::<VolumeMutedDidChangeMessage>("", &msg, out);
        }
        2 => put_frame::<VolumeControlAvailabilityMessage>("", &caps, out),
        3 => {
            // Field 1 holds the capabilities, field 4 is the UID.
            if !bit6 {
                put_field(1, &caps, &mut msg);
            }
            put_uid(4, &mut msg);
            put_frame::<VolumeControlCapabilitiesDidChangeMessage>("", &msg, out);
        }
        4 => {
            // Field 1 is the list of output devices, field 3 is the cluster
            // aware list.
            let list = if bit6 { 3 } else { 1 };
            let mut device = Vec::with_capacity(24);
            for i in 0..=u8::from(bit6) {
                // An output device: field 2 is the UID, field 24 the level,
                // field 25 the available flag, field 37 the capability flags
                // and field 68 the muted flag.
                device.clear();
                if has_uid {
                    put_field(2, uid(pick + i), &mut device);
                }
                put_float(24, level, &mut device);
                put_int(25, available, &mut device);
                put_int(37, capabilities, &mut device);
                put_int(68, muted, &mut device);
                put_field(list, &device, &mut msg);
            }
            put_frame::<UpdateOutputDeviceMessage>("", &msg, out);
        }
        5 => {
            // Field 1 holds the capabilities.
            if !bit6 {
                put_field(1, &caps, &mut msg);
            }
            put_frame::<GetVolumeControlCapabilitiesResultMessage>("", &msg, out);
        }
        6 => {
            // Field 1 is the level.
            put_float(1, level, &mut msg);
            put_frame::<GetVolumeResultMessage>("", &msg, out);
        }
        _ => {
            // Field 1 is the muted flag.
            put_int(1, muted, &mut msg);
            put_frame::<GetVolumeMutedResultMessage>("", &msg, out);
        }
    }
}

/// Appends a device info frame and volume frames that are built from the
/// start of `data`, see the top of the file.
fn put_volume_frames(data: &mut &[u8], out: &mut Vec<u8>) {
    let [v, picks] = take(data);
    let mut info = device_info(v, picks, false);
    info.extend_from_slice(field(data));
    put_frame::<DeviceInfoMessage>("", &info, out);
    for _ in 0..v >> 6 {
        let [kind, level @ .., flags] = take::<6>(data);
        put_volume_frame(kind, level, flags, out);
        if kind & 128 != 0 {
            put_frame::<DeviceInfoMessage>("", &device_info(v, picks, true), out);
        }
    }
}

/// A player path with the client message `client` and the player message
/// `player`.
fn path_of(client: &[u8], player: Option<&[u8]>) -> Vec<u8> {
    let mut path = Vec::with_capacity(client.len() + player.map_or(0, <[u8]>::len) + 8);
    // Field 2 is the client, field 3 is the player.
    put_field(2, client, &mut path);
    if let Some(player) = player {
        put_field(3, player, &mut path);
    }
    path
}

/// The form that a kept client message is cut to.
fn cut_client(client: &NowPlayingClient) -> NowPlayingClient {
    NowPlayingClient {
        bundle_identifier: client.bundle_identifier.clone(),
        display_name: client.display_name.clone(),
        ..Default::default()
    }
}

/// The form that a kept player message is cut to.
fn cut_player(player: &NowPlayingPlayer) -> NowPlayingPlayer {
    NowPlayingPlayer {
        identifier: player.identifier.clone(),
        ..Default::default()
    }
}

/// Makes the app and the player of the built messages active in `state`,
/// see the top of the file. `client` and `player` are the two messages, and
/// `path` is the player path with them. With `more_paths`, the path of the
/// active player is also checked with more names. Stops when a built message
/// is not valid or no app is active.
fn build_state(
    state: &mut NowPlayingState,
    shape: u8,
    more_paths: bool,
    client: &[u8],
    player: Option<&[u8]>,
    path: &[u8],
) {
    type ClientMessage = SetNowPlayingClientMessage;
    type PlayerMessage = SetNowPlayingPlayerMessage;
    if shape & 16 != 0 && !apply_inner::<ClientMessage>(state, client) {
        return;
    }
    let applied = apply_inner::<PlayerMessage>(state, path);
    // The client message alone can make the app active.
    let Some(active) = state.active_player() else {
        return;
    };
    check_kept(active);
    check_path(active, "", 0);
    if more_paths {
        check_more_paths(active);
    }
    if !applied {
        return;
    }
    if shape & 64 != 0 {
        // The same message again changes no kept message.
        let version = state.active_player_version();
        assert!(apply_inner::<PlayerMessage>(state, path));
        assert_eq!(state.active_player_version(), version);
    }
    if shape & 4 == 0 {
        return;
    }
    let active = state.active_player().unwrap();
    // A second message with one long field. The kept message is then above
    // `MAX_KEPT_LEN`, so it is cut.
    let long = [b'a'; MAX_KEPT_LEN];
    let cut_is_player = shape & 8 != 0;
    let (path, had_more) = if cut_is_player {
        let (Some(kept), Some(player)) = (active.player, player) else {
            return;
        };
        // Only the bundle id, so the kept client message does not change.
        let mut client = Vec::new();
        let bundle_id = active.client.bundle_identifier.as_deref();
        put_field(2, bundle_id.unwrap_or_default().as_bytes(), &mut client);
        let mut player = player.to_vec();
        // Field 2 of a player is the display name.
        put_field(2, &long, &mut player);
        (path_of(&client, Some(&player)), *kept != cut_player(kept))
    } else {
        let kept = active.client;
        let mut client = client.to_vec();
        // Field 10 of a client is the icon URL.
        put_field(10, &long, &mut client);
        (path_of(&client, player), *kept != cut_client(kept))
    };
    let version = state.active_player_version();
    assert!(apply_inner::<PlayerMessage>(state, &path));
    let active = state.active_player().unwrap();
    if cut_is_player {
        let kept = active.player.unwrap();
        assert_eq!(*kept, cut_player(kept));
    } else {
        assert_eq!(*active.client, cut_client(active.client));
    }
    // The cut changes the kept message exactly when it had more fields than
    // the cut form.
    assert_eq!(state.active_player_version() != version, had_more);
    check_kept(active);
    check_path(active, "", 0);
}

/// Reads `data` as the parts of two messages that make an app and a player
/// active, and then as a list of frames for that state, see the top of the
/// file.
fn check_built(data: &[u8]) {
    let (shape, mut data) = data.split_first().map_or((0, data), |(s, d)| (*s, d));
    // Bit 7 of the length byte of the bundle id is not part of the length.
    let more_paths = data.first().is_some_and(|len| len & 128 != 0);
    let bundle_id = field(&mut data);
    let more_client = field(&mut data);
    let identifier = field(&mut data);
    let more_player = field(&mut data);
    // Field 2 of a client is the bundle id.
    let mut client = Vec::with_capacity(bundle_id.len() + more_client.len() + 2);
    put_field(2, bundle_id, &mut client);
    if shape & 64 != 0 {
        put_client_fields(&mut data, &mut client);
    }
    client.extend_from_slice(more_client);
    // Field 1 of a player is the identifier.
    let mut player = Vec::with_capacity(identifier.len() + more_player.len() + 2);
    if shape & 2 != 0 {
        put_field(1, identifier, &mut player);
    }
    player.extend_from_slice(more_player);
    let player = (shape & 1 != 0).then_some(&player[..]);
    let path = path_of(&client, player);
    let mut state = NowPlayingState::new();
    build_state(&mut state, shape, more_paths, &client, player, &path);
    if shape & (32 | 128) == 0 {
        check_frames(state, data);
        return;
    }
    let mut all = Vec::new();
    if shape & 32 != 0 {
        // One `SetStateMessage` for the built path comes before the frames
        // of the input: a short run finds few frames that are a now playing
        // message.
        let identifier = String::from_utf8_lossy(field(&mut data));
        let more_state = field(&mut data);
        // Field 9 of a `SetStateMessage` is the player path.
        let mut message = Vec::with_capacity(path.len() + more_state.len() + 4);
        put_field(9, &path, &mut message);
        message.extend_from_slice(more_state);
        all = frame_of::<SetStateMessage>(&identifier, &message);
    }
    if shape & 128 != 0 {
        put_volume_frames(&mut data, &mut all);
    }
    all.extend_from_slice(data);
    check_frames(state, &all);
}

/// Reads `data` as the player path of a `SetNowPlayingPlayerMessage`. This
/// message makes the app and the player of the path active. Then checks the
/// kept messages and the paths. A short run does not find a frame that
/// makes an app active.
fn check_active(data: &[u8]) {
    let mut state = NowPlayingState::new();
    if !apply_inner::<SetNowPlayingPlayerMessage>(&mut state, data) {
        return;
    }
    let Some(active) = state.active_player() else {
        return;
    };
    check_kept(active);
    check_path(active, "", 0);
    check_more_paths(active);
}

/// Reads `data` as a list of frames and applies them to `state`.
fn check_frames(mut state: NowPlayingState, data: &[u8]) {
    let mut volume = VolumeState::new();
    // The last device info that `apply` took.
    let mut info: Option<DeviceInfoMessage> = None;
    // The path and the version of the active player after the last frame.
    let mut last = (path_bytes(&state), state.active_player_version());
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
            // No volume control means no level and no mute value.
            if v.available == Some(false) {
                assert!(v.level.is_none() && v.muted.is_none());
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
        if let Ok(now_playing) = state.apply(&env) {
            // A change of the active player changes the version. The same
            // path that is there means the same version. A path above the
            // size limit is missing, so two missing paths are not compared.
            let path = path_bytes(&state);
            if path != last.0 {
                assert_ne!(state.active_player_version(), last.1);
            } else if path.is_some() {
                assert_eq!(state.active_player_version(), last.1);
            }
            last = (path, state.active_player_version());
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
                // A frame that is no now playing message does not change
                // the state, so the kept messages and the path are the
                // same as after the frame before it. Before the first
                // frame, `build_state` checked them.
                if now_playing {
                    check_kept(active);
                    check_path(active, env.identifier().unwrap_or_default(), env.kind());
                }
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
}

fuzz_target!(|data: &[u8]| {
    check_active(data);
    check_built(data);
    check_frames(NowPlayingState::new(), data);
});
