//! AirPlay data stream: encrypted messages built from the rest of the fuzz
//! input. The first byte holds flags:
//!
//! - bit 0: the payload starts with the plist prefix that the sender writes, so the known layout is
//!   reached more often;
//! - bit 1: an empty `rply` message comes first, which must be skipped;
//! - bit 2: the `sync` message is sent twice in one read;
//! - bit 3: the payload is the whole plain text, with no header added, so any header, size and kind
//!   is read. Bits 0 to 2 and 4 are then not used, and the plist checks are not done;
//! - bit 4: the payload is a plist that the target builds (`build`): a short run does not find a
//!   whole plist. Bit 0 is then not used.
//!
//! Bits 5 to 7 are not used.
//!
//! Then come the chunk sizes (see `chunks::split_sizes`) and the payload.
//!
//! With bit 4, the first byte after the chunk sizes is the shape, and the bytes after it are the
//! data. A byte that is missing counts as 0. The shape:
//!
//! - bits 0 to 1: form. 0: the known layout, with the length as the sender writes it. 1: the known
//!   layout, with the length as an integer object of the width of bits 2 to 3, also when the length
//!   does not fit (then its low bytes). 2: another layout, see bits 2 to 3. 3: form 0, and then one
//!   byte of the payload is replaced. Three input bytes before the data give the position (two
//!   bytes, little-endian, modulo the length of the payload) and the new byte.
//! - bits 2 to 3: with form 1, the width: 1, 2, 4 or 8 bytes. With form 2, the plist that the
//!   encoder of the library writes for 0: `{"params": {"data": data}, "x": 0}`; 1: `{"params":
//!   {"data": text}}`, with the data as text and bytes that are not UTF-8 replaced; 2: `{"x":
//!   {"data": data}}`; 3: `{"params": data}`.
//! - bits 4 to 5: with the known layout, the size of an offset: 1, 2, 4 or 8 bytes.
//! - bits 6 to 7: not used.
//!
//! The known layout is `PAYLOAD_START`, the length, the data, 5 offsets and the trailer of 32
//! bytes. The trailer holds the true start of the offset table, also when form 1 cuts the length.
//!
//! The MRP data must be the same as a non-empty `params.data` from a full
//! plist decode. Empty data gives none. The data, the error and the replies
//! must be the same when the encrypted bytes come in chunks as when they come
//! in one piece.
#![no_main]

mod chunks;

use std::borrow::Cow;

use bytes::{Bytes, BytesMut};
use libfuzzer_sys::fuzz_target;
use ratv_airplay::datastream::{DataStream, HEADER_LEN, MAX_MESSAGE_LEN};
use ratv_airplay::{Error, FrameCipher};
use ratv_codec::bplist::{self, Value};
use ratv_hap::cipher::TAG_LEN;

/// Keys of the sender. The receiver uses them the other way around.
const KEY_A: [u8; 32] = [1; 32];
const KEY_B: [u8; 32] = [2; 32];

/// Size of one encrypted reply: frame length, header and tag.
const REPLY_LEN: usize = 2 + HEADER_LEN + TAG_LEN;

/// Plist start of `{"params": {"data": ...}}` up to the data object. Same as
/// `PAYLOAD_START` in `crates/ratv-airplay/src/datastream.rs`.
const PAYLOAD_START: &[u8] = b"bplist00\xD1\x01\x02\x56params\xD1\x03\x04\x54data";

/// Offsets of objects 0 to 4 in the known layout. Same as `PAYLOAD_OFFSETS` in
/// `crates/ratv-airplay/src/datastream.rs`.
const PAYLOAD_OFFSETS: [u8; 5] = [8, 11, 18, 21, 26];

/// Takes one byte from the start of `data`. 0 when `data` is empty.
fn byte(data: &mut &[u8]) -> u8 {
    let Some((&first, rest)) = data.split_first() else {
        return 0;
    };
    *data = rest;
    first
}

/// Payload in the known layout, with offsets of `offset_size` bytes. `width` is the size of the
/// length of `data` in bytes; a length that does not fit is cut to its low bytes. With `None`,
/// the length is written as the sender writes it.
fn known_layout(data: &[u8], width: Option<usize>, offset_size: usize) -> Vec<u8> {
    let offsets = PAYLOAD_OFFSETS.len();
    let mut out =
        Vec::with_capacity(PAYLOAD_START.len() + 10 + data.len() + offsets * offset_size + 32);
    out.extend_from_slice(PAYLOAD_START);
    let len = data.len() as u64;
    let width = width.or(match len {
        0..15 => None,
        15..=0xFF => Some(1),
        0x100..=0xFFFF => Some(2),
        0x1_0000..=0xFFFF_FFFF => Some(4),
        _ => Some(8),
    });
    match width {
        // Short data has its length in the marker.
        None => out.push(0x40 | len as u8),
        // Marker 0x4F, then the length as an integer object.
        Some(width) => {
            out.extend_from_slice(&[0x4F, 0x10 | width.trailing_zeros() as u8]);
            out.extend_from_slice(&len.to_be_bytes()[8 - width..]);
        }
    }
    out.extend_from_slice(data);
    let table = out.len() as u64;
    for offset in PAYLOAD_OFFSETS {
        out.extend_from_slice(&u64::from(offset).to_be_bytes()[8 - offset_size..]);
    }
    // Trailer: 6 unused bytes, offset size, reference size 1, object count, top object 0, offset
    // table position.
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, offset_size as u8, 1]);
    out.extend_from_slice(&(offsets as u64).to_be_bytes());
    out.extend_from_slice(&0u64.to_be_bytes());
    out.extend_from_slice(&table.to_be_bytes());
    out
}

/// Dictionary with one entry.
fn dict<'a>(key: &'static str, value: Value<'a>) -> Value<'a> {
    Value::Dict(vec![(Cow::Borrowed(key), value)])
}

/// Builds the payload plist from `data`: the shape byte and the data, see the top of the file.
fn build(mut data: &[u8]) -> Vec<u8> {
    let shape = byte(&mut data);
    let pick = (shape >> 2) & 3;
    let offset_size = 1 << ((shape >> 4) & 3);
    match shape & 3 {
        0 => known_layout(data, None, offset_size),
        1 => known_layout(data, Some(1 << pick), offset_size),
        2 => {
            let bytes = Value::Data(Cow::Borrowed(data));
            let plist = match pick {
                0 => Value::Dict(vec![
                    (Cow::Borrowed("params"), dict("data", bytes)),
                    (Cow::Borrowed("x"), Value::Int(0)),
                ]),
                1 => {
                    let text = Value::String(String::from_utf8_lossy(data));
                    dict("params", dict("data", text))
                }
                2 => dict("x", dict("data", bytes)),
                _ => dict("params", bytes),
            };
            plist.encode()
        }
        _ => {
            let position = usize::from(u16::from_le_bytes([byte(&mut data), byte(&mut data)]));
            let new = byte(&mut data);
            let mut payload = known_layout(data, None, offset_size);
            let len = payload.len();
            payload[position % len] = new;
            payload
        }
    }
}

/// Message with a header of `kind` and `payload`.
fn message(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut msg = vec![0u8; HEADER_LEN];
    msg.extend_from_slice(payload);
    let size = u32::try_from(msg.len()).expect("size checked by caller");
    msg[..4].copy_from_slice(&size.to_be_bytes());
    msg[4..8].copy_from_slice(kind);
    if kind == b"sync" {
        msg[16..20].copy_from_slice(b"comm");
    }
    msg
}

impl chunks::Stream for DataStream {
    type Item = Bytes;
    type Error = Error;

    fn feed(&mut self, part: &[u8]) {
        self.receive_buffer(part.len()).extend_from_slice(part);
    }

    fn poll(&mut self) -> Result<Option<Bytes>, Error> {
        DataStream::poll(self)
    }
}

/// Decodes `wire` in one piece and in chunks with sizes from `sizes`. The
/// data, the error and the replies must be the same. Returns the one-piece
/// result and the number of bytes of the queued replies.
fn decode(sizes: &[u8], wire: &[u8]) -> (chunks::Decoded<Bytes, Error>, usize) {
    let receiver = || DataStream::new(FrameCipher::new(&KEY_B, &KEY_A), 1);
    let mut stream = receiver();
    let whole = chunks::whole(&mut stream, wire);
    let mut parts = receiver();
    chunks::check(&mut parts, sizes, wire, &whole);
    let replies = stream.take_transmit();
    assert_eq!(replies, parts.take_transmit());
    (whole, replies.len())
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, data)) = data.split_first() else {
        return;
    };
    let Some((sizes, rest)) = chunks::split_sizes(data) else {
        return;
    };
    let mut wire = BytesMut::new();
    let mut sender = FrameCipher::new(&KEY_A, &KEY_B);
    if flags & 8 != 0 {
        sender.seal(rest, &mut wire);
        let (whole, replies) = decode(sizes, &wire);
        // Empty data is not returned. Each reply is a full frame.
        assert!(whole.items.iter().all(|d| !d.is_empty()));
        assert_eq!(replies % REPLY_LEN, 0);
        return;
    }
    let payload = if flags & 16 != 0 {
        build(rest)
    } else {
        let mut payload = Vec::new();
        if flags & 1 != 0 {
            payload.extend_from_slice(PAYLOAD_START);
        }
        payload.extend_from_slice(rest);
        payload
    };
    if HEADER_LEN + payload.len() > MAX_MESSAGE_LEN {
        return;
    }
    let sync = message(b"sync", &payload);
    let copies = if flags & 4 != 0 { 2 } else { 1 };

    let mut plain = Vec::new();
    if flags & 2 != 0 {
        plain.extend_from_slice(&message(b"rply", &[]));
    }
    for _ in 0..copies {
        plain.extend_from_slice(&sync);
    }

    sender.seal(&plain, &mut wire);
    let (whole, replies) = decode(sizes, &wire);

    let decoded = bplist::decode(&payload);
    let expected = decoded.as_ref().ok().and_then(|plist| {
        plist
            .get("params")
            .and_then(|p| p.get("data"))
            .and_then(Value::as_bytes)
            .filter(|d| !d.is_empty())
            .map(<[u8]>::to_vec)
    });
    if whole.error.is_some() {
        // An empty payload is not decoded, so only a full decode can fail.
        // It fails at the first `sync` message, before any data.
        assert!(!payload.is_empty() && decoded.is_err());
        assert!(whole.items.is_empty());
    } else {
        // Messages without data are skipped.
        let count = if expected.is_some() { copies } else { 0 };
        assert_eq!(whole.items.len(), count);
        assert!(
            whole
                .items
                .iter()
                .all(|got| Some(&got[..]) == expected.as_deref())
        );
    }
    // Each `sync` message is answered, also the one that fails. The run stops
    // at the first error.
    let answered = if whole.error.is_some() { 1 } else { copies };
    assert_eq!(replies, answered * REPLY_LEN);
});
