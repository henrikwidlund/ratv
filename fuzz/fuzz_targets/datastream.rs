//! AirPlay data stream: encrypted messages built from the rest of the fuzz
//! input. The first byte holds flags:
//!
//! - bit 0: the payload starts with the plist prefix that the sender writes,
//!   so the known layout is reached more often;
//! - bit 1: an empty `rply` message comes first, which must be skipped;
//! - bit 2: the `sync` message is sent twice in one read;
//! - bit 3: the payload is the whole plain text, with no header added, so
//!   any header, size and kind is read. Bits 0 to 2 are then not used, and
//!   the plist checks are not done.
//!
//! Bits 4 to 7 are not used.
//!
//! Then come the chunk sizes (see `chunks::split_sizes`) and the payload.
//!
//! The MRP data must be the same as a non-empty `params.data` from a full
//! plist decode. Empty data gives none. The data, the error and the replies
//! must be the same when the encrypted bytes come in chunks as when they come
//! in one piece.
#![no_main]

mod chunks;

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
    let mut payload = Vec::new();
    if flags & 1 != 0 {
        payload.extend_from_slice(PAYLOAD_START);
    }
    payload.extend_from_slice(rest);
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
