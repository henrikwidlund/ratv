//! HTTP/RTSP parser on a channel. The first byte holds flags, then come the
//! chunk sizes (see `chunks::split_sizes`). Bit 1 of the flags puts a long
//! header line before the rest, so that the end of the head comes near
//! `MAX_HEAD_LEN`. Bit 0 turns on encryption: the rest, with the long line of
//! bit 1, is encrypted before it is fed. The messages and the error must be
//! the same when the input comes in chunks as when it comes in one piece.
//! Each message is also read as an RTSP response and as a password
//! challenge, see `answer::check`.
//!
//! Bit 2 with bit 0 adds a second pass with one changed byte in the
//! encrypted bytes. The three bytes after the chunk sizes give the position
//! (two bytes, little-endian, modulo the length) and the bits to flip (0
//! flips bit 0). The changed frame fails to decrypt or stays incomplete, so
//! each message of this pass must be one of the first messages of the first
//! pass, in the same order. In chunks, this pass gives at least as many
//! messages as in one piece, and it ends with an error if and only if the
//! pass in one piece does.
//!
//! Bit 3 builds one message (`build`): a short run does not find the end of
//! a head. The bytes after the chunk sizes, and after the three bytes of bit
//! 2 when they are there, are read as the parts of the message. The built
//! bytes take their place before the steps of bit 1 and bit 0.
//!
//! A field is one length byte `L` and then `L % 32` bytes, or fewer at the
//! end of the input. The first byte is the shape:
//!
//! - bits 0 to 1: start line. 0: three fields. 1: `RTSP/1.0` and two fields. 2: `HTTP/1.1` and two
//!   fields. 3: `RTSP/1.0 200 OK`.
//! - bits 2 to 3: number of header lines. Each is a field, `: ` and a field.
//! - bit 4: adds the header `CSeq: ` with a field as its value.
//! - bits 5 to 6: body. 0: no `Content-Length` header. 1: `Content-Length` is the length of the
//!   body field. 2: it is that length plus 1 plus the next input byte. 3: its value is a field.
//! - bit 7: with body 2, adds `MAX_BODY_LEN` to the value, so the parser refuses the message. Else
//!   no effect.
//!
//! Then come the fields in this order: the start line, the header lines,
//! the `CSeq` value, the value of body 3, the extra byte of body 2 (0 at the
//! end of the input), the body. The body field is read and written in each
//! body mode. The input bytes that are left come after the body as they
//! are. The fields are used as they are, so a field can hold a space, a line
//! break, a `:` or bytes that are not UTF-8.
//!
//! Bit 2 of the flags without bit 0 has no effect. Bits 4 to 7 of the flags
//! are not used.
#![no_main]

mod answer;
mod chunks;

use bytes::BytesMut;
use libfuzzer_sys::fuzz_target;
use ratv_airplay::http::{MAX_BODY_LEN, MAX_HEAD_LEN, Message};
use ratv_airplay::{Channel, Error, FrameCipher, rtsp};

/// Keys of the sender. The receiver uses them the other way around.
const KEY_A: [u8; 32] = [1; 32];
const KEY_B: [u8; 32] = [2; 32];

/// Start of a request with an open header line.
const LONG_START: &[u8] = b"GET / HTTP/1.1\r\nX: ";

/// Length of the long start with bit 1, a bit less than `MAX_HEAD_LEN`.
const LONG_LEN: usize = MAX_HEAD_LEN - 64;

impl chunks::Stream for Channel {
    type Item = Message;
    type Error = Error;

    fn feed(&mut self, part: &[u8]) {
        self.receive_buffer(part.len()).extend_from_slice(part);
    }

    fn poll(&mut self) -> Result<Option<Message>, Error> {
        self.poll_message()
    }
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

/// Builds one message from `data`, see the top of the file. `None` when
/// `data` is empty.
fn build(data: &[u8]) -> Option<Vec<u8>> {
    let (&shape, mut data) = data.split_first()?;
    let mut out = Vec::with_capacity(data.len() + 128);
    let fields = match shape & 3 {
        0 => 3,
        1 => {
            out.extend_from_slice(b"RTSP/1.0 ");
            2
        }
        2 => {
            out.extend_from_slice(b"HTTP/1.1 ");
            2
        }
        _ => {
            out.extend_from_slice(b"RTSP/1.0 200 OK");
            0
        }
    };
    for i in 0..fields {
        if i > 0 {
            out.push(b' ');
        }
        out.extend_from_slice(field(&mut data));
    }
    out.extend_from_slice(b"\r\n");
    for _ in 0..shape >> 2 & 3 {
        out.extend_from_slice(field(&mut data));
        out.extend_from_slice(b": ");
        out.extend_from_slice(field(&mut data));
        out.extend_from_slice(b"\r\n");
    }
    if shape & 0x10 != 0 {
        out.extend_from_slice(b"CSeq: ");
        out.extend_from_slice(field(&mut data));
        out.extend_from_slice(b"\r\n");
    }
    let mode = shape >> 5 & 3;
    let value = if mode == 3 { field(&mut data) } else { &[] };
    let mut extra = 0;
    if mode == 2
        && let Some((&byte, rest)) = data.split_first()
    {
        extra = usize::from(byte);
        data = rest;
    }
    let body = field(&mut data);
    if mode != 0 {
        out.extend_from_slice(b"Content-Length: ");
        match mode {
            1 => out.extend_from_slice(body.len().to_string().as_bytes()),
            2 => {
                let over = if shape & 0x80 != 0 { MAX_BODY_LEN } else { 0 };
                let len = body.len() + 1 + extra + over;
                out.extend_from_slice(len.to_string().as_bytes());
            }
            _ => out.extend_from_slice(value),
        }
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(body);
    out.extend_from_slice(data);
    Some(out)
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, data)) = data.split_first() else {
        return;
    };
    let Some((sizes, rest)) = chunks::split_sizes(data) else {
        return;
    };
    let (change, rest) = if flags & 5 == 5 {
        let Some((change, rest)) = rest.split_first_chunk::<3>() else {
            return;
        };
        (Some(*change), rest)
    } else {
        (None, rest)
    };
    let built;
    let rest = if flags & 8 != 0 {
        let Some(message) = build(rest) else {
            return;
        };
        built = message;
        &built[..]
    } else {
        rest
    };
    let mut long = Vec::new();
    let rest = if flags & 2 != 0 {
        long.reserve(LONG_LEN + rest.len());
        long.extend_from_slice(LONG_START);
        long.resize(LONG_LEN, b'a');
        long.extend_from_slice(rest);
        &long[..]
    } else {
        rest
    };
    let encrypted = flags & 1 != 0;
    let channel = || {
        let mut channel = Channel::new();
        if encrypted {
            channel.enable_encryption(FrameCipher::new(&KEY_B, &KEY_A));
        }
        channel
    };
    let mut wire = BytesMut::new();
    let input = if encrypted {
        FrameCipher::new(&KEY_A, &KEY_B).seal(rest, &mut wire);
        &wire[..]
    } else {
        rest
    };
    let whole = chunks::whole(&mut channel(), input);
    chunks::check(&mut channel(), sizes, input, &whole);
    for m in &whole.items {
        let _ = (m.status(), m.method(), m.uri(), m.body());
        let _ = (m.is_response(), m.protocol(), m.header("CSeq"), m.cseq());
        let _ = m.headers().count();
        let _ = (
            rtsp::check(m),
            rtsp::event_port(m),
            rtsp::data_stream_port(m),
        );
        answer::check(m);
    }
    if let Some([low, high, bits]) = change
        && !wire.is_empty()
    {
        let at = usize::from(u16::from_le_bytes([low, high])) % wire.len();
        wire[at] ^= bits.max(1);
        let one_piece = chunks::whole(&mut channel(), &wire);
        assert!(whole.items.starts_with(&one_piece.items));
        let mut in_parts = channel();
        let mut count = 0;
        let mut failed = false;
        'parts: for part in chunks::chunks(sizes, &wire) {
            chunks::Stream::feed(&mut in_parts, part);
            loop {
                match in_parts.poll_message() {
                    Ok(Some(m)) => {
                        assert_eq!(whole.items.get(count), Some(&m));
                        count += 1;
                    }
                    Ok(None) => break,
                    Err(_) => {
                        failed = true;
                        break 'parts;
                    }
                }
            }
        }
        // In one piece, a frame that fails to decrypt hides the messages
        // before it.
        assert!(count >= one_piece.items.len());
        assert_eq!(failed, one_piece.error.is_some());
    }
});
