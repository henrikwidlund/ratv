//! Companion frames and the messages inside them. The input starts with the
//! chunk sizes (see `chunks::split_sizes`). The frames and the error must be
//! the same when the rest comes in chunks as when it comes in one piece.
//! The same holds with encryption on, for the rest as it is and for the
//! plain frames sealed as the device seals them.
//!
//! Bit 2 of the first byte builds one message (`build`): a short run does
//! not find the keys that the readers look for. The bytes after the chunk
//! sizes are read as the parts of the message. The built frame takes their
//! place, and the input bytes that are left come after it as they are. Bit 3
//! of the first byte adds `_pd` data to the built message, as a pairing
//! reply has it: a short run does not find that key with data. Bits 4 to 7
//! of the first byte are not used.
//!
//! The built frame is one type byte from the input, the length and the
//! payload: an OPACK dictionary. A byte that is missing at the end of the
//! input counts as 0. A field is one length byte `L` and then `L % 32`
//! bytes, or fewer at the end of the input. A text is a field; bytes that
//! are not UTF-8 are replaced. The parts come in this order:
//!
//! - The type byte of the frame.
//! - Byte A. Bits 0 to 1: `_t`. 0: a value. 1 to 3: that integer. Bits 2 to 5: `_i`. 0 to 10: the
//!   event id with that index in `EVENTS`. 11: `_tiStart`. 12: a text. 13: a value. 14 to 15: no
//!   `_i`. Bit 6 adds `_x` with a value. Bit 7 adds `_ec`, `_em` and `_ed`, each with a value.
//! - The bytes of `_t`, `_i`, `_x`, `_ec`, `_em` and `_ed`, where byte A asks for them.
//! - With bit 3 of the first byte: a field. It is the data of `_pd`.
//! - Byte B. Exactly 0: no `_c`. Exactly 1: `_c` is a value. Each other byte: `_c` is a dictionary
//!   with `B % 8` entries, and the bits 6 and 7 count.
//! - With bit 7 of byte B: the bytes of a type 5 value, with no type byte, and a value. They are
//!   the first two entries of `_c`: `AppInfos` and `AppCountKey`. A short run does not find the two
//!   keys in one message.
//! - With bit 6 of byte B: a field. It is the data of the entry `_tiD`, which comes after the two
//!   entries of bit 7, or first with bit 7 clear. A short run rarely finds it in a `_tiC` event.
//! - The `B % 8` entries. An entry is a key byte and a value. The key byte, modulo 16, is the index
//!   into `KEYS`; 15 means a text as the key.
//!
//! A reader takes the first entry with a key, so a later entry with the same key is not read.
//!
//! A value is a type byte, modulo 10, and its bytes:
//!
//! - 0: integer of 8 bytes, little-endian.
//! - 1: float of the bits of 8 bytes, little-endian.
//! - 2: boolean, the low bit of one byte.
//! - 3: text.
//! - 4: data of a field.
//! - 5: dictionary with one app, as `AppInfos` holds it: a text as the key, and a dictionary with
//!   the members of `APP_KEYS`. One byte holds 2 bits for each member, the first member in the low
//!   bits. 0: not there. 1: a text for the name, a field for the image, one byte for each of the
//!   two integers. 2: an empty text, empty data or 0. 3: a boolean. Only 1 reads input bytes.
//! - 6: array. One byte, modulo 4, is the number of values.
//! - 7: dictionary. One byte, modulo 4, is the number of entries.
//! - 8: text of 1 to 3 decimal numbers with `.` between them. One byte, modulo 3, plus 1 is the
//!   count. The first number is 599 plus one byte modulo 3, the second is 19 plus one byte modulo
//!   3, the third is the number of 5 bytes, little-endian, which can be too large for 32 bits. Only
//!   the numbers of the count read input bytes.
//! - 9: integer of one byte, 0 to 255.
//!
//! The types 6 and 7 nest at most 3 deep. Below that they count as type 0.
#![no_main]

mod chunks;
mod text_payload;

use std::borrow::Cow;
use std::fmt::Write as _;

use libfuzzer_sys::fuzz_target;
use ratv_codec::opack::Value;
use ratv_companion::message::{self, Event, Message, event};
use ratv_companion::{Connection, Error, Frame, pairing, text_input};
use ratv_hap::SharedSecret;

/// Largest frame the fuzz connections accept.
const MAX_FRAME_LEN: usize = 1 << 16;

/// Event ids of a built message.
const EVENTS: [&str; 11] = [
    event::MEDIA_CONTROL,
    event::MEDIA_CONTROL_STATUS,
    event::SYSTEM_STATUS,
    event::TV_SYSTEM_STATUS,
    event::TEXT_INPUT_STARTED,
    event::TEXT_INPUT_STOPPED,
    event::TEXT_INPUT_CHANGED,
    event::SUPPORTED_ACTIONS,
    event::NOW_PLAYING_INFO,
    event::SIRI_STATUS,
    event::SIRI_ENDPOINT,
];

/// Content keys that the readers use.
const KEYS: [&str; 15] = [
    "_tiD",
    "_tiV",
    "_sid",
    "_vol",
    "MessageKeyVolume",
    "MediaControlFlags",
    "_mcF",
    "state",
    "AppInfos",
    "AppCountKey",
    "_siriInfo",
    "deviceCapabilitiesV2",
    "_sv",
    "GuideSupportedKey",
    "_i",
];

/// Members of an app that `app_details_response` reads: the name, the image
/// and two integers.
const APP_KEYS: [&str; 4] = [
    "LocalizedAppName",
    "ImageKey",
    "ApplicationTypeKey",
    "ApplicationGenreKey",
];

/// Deepest level of an array or a dictionary inside a value.
const MAX_DEPTH: u8 = 3;

impl chunks::Stream for Connection {
    type Item = Frame;
    type Error = Error;

    fn feed(&mut self, part: &[u8]) {
        self.receive_buffer(part.len()).extend_from_slice(part);
    }

    fn poll(&mut self) -> Result<Option<Frame>, Error> {
        self.poll_frame()
    }
}

/// Input bytes of a built message, see the top of the file.
struct Parts<'a>(&'a [u8]);

impl<'a> Parts<'a> {
    /// Takes `N` bytes. A byte that is missing is 0.
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let (part, rest) = self.0.split_at(N.min(self.0.len()));
        self.0 = rest;
        let mut bytes = [0; N];
        bytes[..part.len()].copy_from_slice(part);
        bytes
    }

    /// Takes one byte, or 0 at the end of the input.
    fn byte(&mut self) -> u8 {
        let [byte] = self.bytes();
        byte
    }

    /// Takes one field: a length byte `L`, then `L % 32` bytes, or fewer at
    /// the end of the input.
    fn field(&mut self) -> &'a [u8] {
        let len = usize::from(self.byte() % 32).min(self.0.len());
        let (field, rest) = self.0.split_at(len);
        self.0 = rest;
        field
    }

    /// Takes one field as text. Bytes that are not UTF-8 are replaced.
    fn text(&mut self) -> Value<'a> {
        Value::Str(String::from_utf8_lossy(self.field()))
    }

    /// Takes one value. `depth` is the number of arrays and dictionaries of
    /// the types 6 and 7 around it.
    fn value(&mut self, depth: u8) -> Value<'a> {
        match self.byte() % 10 {
            1 => Value::Float(f64::from_le_bytes(self.bytes())),
            2 => Value::Bool(self.byte() & 1 != 0),
            3 => self.text(),
            4 => Value::Data(Cow::Borrowed(self.field())),
            5 => self.app(),
            6 if depth < MAX_DEPTH => {
                let count = self.byte() % 4;
                Value::Array((0..count).map(|_| self.value(depth + 1)).collect())
            }
            7 if depth < MAX_DEPTH => {
                let count = self.byte() % 4;
                Value::Dict((0..count).map(|_| self.entry(depth + 1)).collect())
            }
            8 => Value::Str(Cow::Owned(self.version())),
            9 => Value::Int(self.byte().into()),
            _ => Value::Int(i64::from_le_bytes(self.bytes())),
        }
    }

    /// Takes one entry of a dictionary: a key byte and a value.
    fn entry(&mut self, depth: u8) -> (Value<'a>, Value<'a>) {
        let index = usize::from(self.byte()) % (KEYS.len() + 1);
        let key = match KEYS.get(index) {
            Some(&key) => Value::from(key),
            None => self.text(),
        };
        (key, self.value(depth))
    }

    /// Takes a dictionary with one app, as `AppInfos` holds it.
    fn app(&mut self) -> Value<'a> {
        let id = self.text();
        let picks = self.byte();
        let mut members = Vec::with_capacity(APP_KEYS.len());
        for (i, &key) in APP_KEYS.iter().enumerate() {
            let value = match (picks >> (2 * i) & 3, i) {
                (0, _) => continue,
                (1, 0) => self.text(),
                (1, 1) => Value::Data(Cow::Borrowed(self.field())),
                (1, _) => Value::Int(self.byte().into()),
                (2, 0) => Value::from(""),
                (2, 1) => Value::Data(Cow::Borrowed(&[])),
                (2, _) => Value::Int(0),
                _ => Value::Bool(true),
            };
            members.push((Value::from(key), value));
        }
        Value::Dict(vec![(id, Value::Dict(members))])
    }

    /// Takes a source version: 1 to 3 decimal numbers around "600.20".
    fn version(&mut self) -> String {
        let count = self.byte() % 3 + 1;
        let mut version = (599 + u32::from(self.byte() % 3)).to_string();
        if count > 1 {
            let _ = write!(version, ".{}", 19 + self.byte() % 3);
        }
        if count > 2 {
            let [a, b, c, d, e] = self.bytes();
            let third = u64::from_le_bytes([a, b, c, d, e, 0, 0, 0]);
            let _ = write!(version, ".{third}");
        }
        version
    }
}

/// Builds one frame with a message from `data`, see the top of the file.
/// The bytes of `data` that are left come after the frame. `pairing` adds
/// `_pd` data.
fn build(data: &[u8], pairing: bool) -> Vec<u8> {
    let mut parts = Parts(data);
    let ty = parts.byte();
    let a = parts.byte();
    let mut message = Vec::with_capacity(8);
    let kind = match a & 3 {
        0 => parts.value(0),
        kind => Value::Int(kind.into()),
    };
    message.push((Value::from("_t"), kind));
    let id = match usize::from(a >> 2 & 15) {
        11 => Some(Value::from("_tiStart")),
        12 => Some(parts.text()),
        13 => Some(parts.value(0)),
        index => EVENTS.get(index).map(|&id| Value::from(id)),
    };
    if let Some(id) = id {
        message.push((Value::from("_i"), id));
    }
    if a & 0x40 != 0 {
        message.push((Value::from("_x"), parts.value(0)));
    }
    if a & 0x80 != 0 {
        for key in ["_ec", "_em", "_ed"] {
            message.push((Value::from(key), parts.value(0)));
        }
    }
    if pairing {
        let data = Value::Data(Cow::Borrowed(parts.field()));
        message.push((Value::from("_pd"), data));
    }
    match parts.byte() {
        0 => {}
        1 => message.push((Value::from("_c"), parts.value(0))),
        b => {
            let mut content = Vec::with_capacity(10);
            if b & 0x80 != 0 {
                content.push((Value::from("AppInfos"), parts.app()));
                content.push((Value::from("AppCountKey"), parts.value(0)));
            }
            if b & 0x40 != 0 {
                let data = Value::Data(Cow::Borrowed(parts.field()));
                content.push((Value::from("_tiD"), data));
            }
            content.extend((0..b % 8).map(|_| parts.entry(0)));
            message.push((Value::from("_c"), Value::Dict(content)));
        }
    }
    let payload = Value::Dict(message).encode();
    let len = u32::try_from(payload.len()).expect("payload length fits in 32 bits");
    let mut out = Vec::with_capacity(4 + payload.len() + parts.0.len());
    out.push(ty);
    out.extend_from_slice(&len.to_be_bytes()[1..]);
    out.extend_from_slice(&payload);
    out.extend_from_slice(parts.0);
    out
}

/// Connection of the client side with encryption on.
fn encrypted(secret: &SharedSecret, max_frame_len: usize) -> Connection {
    let mut conn = Connection::with_max_frame_len(max_frame_len);
    conn.enable_encryption(secret);
    conn
}

/// Feeds `data` to encrypted connections, in one piece and in chunks.
/// Returns the result of the one piece.
fn encrypted_pass(
    secret: &SharedSecret,
    max_frame_len: usize,
    sizes: &[u8],
    data: &[u8],
) -> chunks::Decoded<Frame, Error> {
    let whole = chunks::whole(&mut encrypted(secret, max_frame_len), data);
    chunks::check(&mut encrypted(secret, max_frame_len), sizes, data, &whole);
    whole
}

fuzz_target!(|data: &[u8]| {
    let Some((sizes, rest)) = chunks::split_sizes(data) else {
        return;
    };
    let built;
    let rest = if data[0] & 4 != 0 {
        built = build(rest, data[0] & 8 != 0);
        &built[..]
    } else {
        rest
    };
    let whole = chunks::whole(&mut Connection::with_max_frame_len(MAX_FRAME_LEN), rest);
    chunks::check(
        &mut Connection::with_max_frame_len(MAX_FRAME_LEN),
        sizes,
        rest,
        &whole,
    );
    // Input that is not sealed: only empty frames pass.
    let secret = SharedSecret::from_bytes(&[7; 32]);
    let unsealed = encrypted_pass(&secret, MAX_FRAME_LEN, sizes, rest);
    assert!(unsealed.items.iter().all(|f| f.payload.is_empty()));
    // The plain frames, sealed as the device would. An empty frame is sent
    // with a tag or with no payload, by the low bit of its type.
    let mut device = Connection::new();
    device.enable_device_encryption(&secret);
    let mut sealed = Vec::new();
    for frame in &whole.items {
        if frame.payload.is_empty() && frame.ty.0 & 1 == 1 {
            sealed.extend_from_slice(&[frame.ty.0, 0, 0, 0]);
        } else {
            device.send(frame.ty, &frame.payload);
            sealed.extend_from_slice(&device.take_transmit());
        }
    }
    // The tag makes a sealed frame longer than the plain frame.
    let opened = encrypted_pass(&secret, MAX_FRAME_LEN + 16, sizes, &sealed);
    assert!(opened.error.is_none());
    assert_eq!(opened.items, whole.items);
    for frame in &whole.items {
        // `decode_reply` returns the data or the device error of `decode`,
        // and adds the frame to every other error.
        let reply = pairing::decode_reply(frame);
        match pairing::decode(&frame.payload) {
            Ok(data) => assert_eq!(reply, Ok(data)),
            Err(e @ Error::Device { .. }) => assert_eq!(reply, Err(e)),
            Err(e) => {
                assert!(matches!(reply, Err(Error::PairingReply { source, .. }) if *source == e))
            }
        }
        let Ok(msg) = Message::decode(&frame.payload) else {
            continue;
        };
        let _ = (msg.id(), msg.kind(), msg.xid(), msg.error());
        let _ = Event::parse(&msg);
        // The texts of a payload fit the frame that held them.
        if let Ok(Some(payload)) = text_input::payload(&msg) {
            text_payload::check(&payload, frame.payload.len());
        }
        let _ = message::session_start_response(&msg);
        // A volume that is not finite is an error.
        assert!(message::volume_response(&msg).map_or(true, f64::is_finite));
        let _ = message::media_control_status(&msg);
        let _ = message::apps_response(&msg);
        // An image has bytes and fits the frame that held it, and a second
        // read gives the same result.
        let details = message::app_details_response(&msg);
        if let Ok(details) = &details {
            let image = details.app.as_ref().and_then(|app| app.image.as_ref());
            assert!(image.is_none_or(|i| !i.is_empty() && i.len() <= frame.payload.len()));
        }
        assert_eq!(message::app_details_response(&msg), details);
        let _ = message::attention_response(&msg);
        let _ = message::siri_enabled(&msg);
        let _ = message::has_toggle_captions(&msg);
        let _ = message::siri_status_enabled(&msg);
        let _ = message::accounts_response(&msg);
        let _ = message::touch_start_response(&msg);
        // `into_result` is an error exactly when the message has one.
        let error = msg.error();
        assert_eq!(msg.into_result().err(), error);
    }
});
