//! Password challenge parser. The input is the value of the
//! `WWW-Authenticate` header of a 401 response. Each input is read two ways
//! (`check`): as it is, and as the parts of a value that the target builds
//! (`built`). A short run does not find the scheme and the names of the
//! parameters, so the input as it is does not get past the check of the
//! scheme. Input that is not UTF-8 or has a line break is skipped: the
//! message parser does not give such a value. Input that makes the head
//! longer than `MAX_HEAD_LEN` is skipped too. A challenge that was taken is
//! answered, see `answer::check`.
//!
//! Input of the built read: the first byte is the shape, the second byte,
//! modulo 8, is the number of parameters. A field is one length byte `L` and
//! then `L % 32` bytes, or fewer at the end of the input. A byte that is
//! missing counts as 0. The shape:
//!
//! - bit 0: the scheme is `Digest`. Clear: the scheme is a field.
//! - bit 1: exact. `realm` and `nonce` come first, each with a field as its quoted value.
//! - bit 2: the blank after the scheme is a tab.
//! - bit 3: the scheme is in upper case.
//! - bit 4: no `,` and no blank come after the last part of the value.
//! - bits 5 to 7: not used.
//!
//! Then come the field of the scheme, with bit 0 clear, the two fields of
//! bit 1, and the parameters. A parameter is a name byte and a field:
//!
//! - bits 0 to 2: index into `NAMES`. 7: the name is a field, which comes before the value.
//! - bit 3: the name is in upper case.
//! - bit 4: the value is quoted.
//! - bit 5: the value is `MD5`, and no field is read for it.
//! - bit 6: a blank comes before and after `=`.
//! - bit 7: the parameter ends with `,`. Clear: with `,` and a blank.
//!
//! A scheme, a name and a value are text: bytes that are not UTF-8 are
//! replaced. A quoted value is written as it is, so it can hold a `"` or a
//! `\`.
//!
//! In the exact form each byte of the realm, of the nonce and of a value is
//! mapped to printable ASCII without `"` and `\`, and for a value that is not
//! quoted also without `,`, blank and `=`. The name of a parameter is
//! `algorithm`, `stale` or `domain` (the index modulo 3), and the value of
//! `algorithm` is `MD5`, with no field read for it. Such a value with the
//! scheme `Digest` must give a challenge, and the answer must hold its realm
//! and its nonce (`check_exact`).
#![no_main]

mod answer;

use std::borrow::Cow;

use bytes::BytesMut;
use libfuzzer_sys::fuzz_target;
use ratv_airplay::http::{MAX_HEAD_LEN, Message, write_response};

/// Room for the status line and the header name.
const HEAD_ROOM: usize = 64;

/// Parameter names that `Challenge::parse` in crates/ratv-airplay/src/rtsp.rs
/// knows, and two that it ignores. The last three are the names of the exact
/// form.
const NAMES: [&str; 7] = [
    "realm",
    "nonce",
    "qop",
    "opaque",
    "algorithm",
    "stale",
    "domain",
];

/// Takes one byte from the start of `data`. 0 when `data` is empty.
fn byte(data: &mut &[u8]) -> u8 {
    data.split_off_first().copied().unwrap_or(0)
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

/// Appends `text` to `out`, in upper case with `upper`.
fn push_case(out: &mut String, text: &str, upper: bool) {
    let start = out.len();
    out.push_str(text);
    if upper {
        out[start..].make_ascii_uppercase();
    }
}

/// Appends `bytes` to `out`, each mapped to printable ASCII without `"` and
/// `\`. A `,`, a blank and a `=` are kept only with `quoted`.
fn push_plain(out: &mut String, bytes: &[u8], quoted: bool) {
    out.extend(bytes.iter().map(|b| match b' ' + b % 95 {
        b'"' => '\'',
        b'\\' => '/',
        b',' if !quoted => ';',
        b' ' if !quoted => '_',
        b'=' if !quoted => '-',
        mapped => char::from(mapped),
    }));
}

/// Builds a header value from `data`, see the top of the file.
fn built(mut data: &[u8]) -> String {
    let shape = byte(&mut data);
    let count = byte(&mut data) % 8;
    let exact = shape & 2 != 0;
    let mut out = String::with_capacity(512);
    let scheme = if shape & 1 != 0 {
        Cow::Borrowed("Digest")
    } else {
        String::from_utf8_lossy(field(&mut data))
    };
    push_case(&mut out, &scheme, shape & 8 != 0);
    out.push(if shape & 4 != 0 { '\t' } else { ' ' });
    // Separator after the last part written.
    let mut sep = "";
    if exact {
        for name in &NAMES[..2] {
            out.push_str(sep);
            out.push_str(name);
            out.push_str("=\"");
            push_plain(&mut out, field(&mut data), true);
            out.push('"');
            sep = ", ";
        }
    }
    for _ in 0..count {
        out.push_str(sep);
        let kind = byte(&mut data);
        let index = usize::from(kind & 7);
        let name = if exact {
            Cow::Borrowed(NAMES[4 + index % 3])
        } else if let Some(name) = NAMES.get(index) {
            Cow::Borrowed(*name)
        } else {
            String::from_utf8_lossy(field(&mut data))
        };
        push_case(&mut out, &name, kind & 8 != 0);
        out.push_str(if kind & 0x40 != 0 { " = " } else { "=" });
        let quoted = kind & 0x10 != 0;
        if quoted {
            out.push('"');
        }
        if kind & 0x20 != 0 || exact && index % 3 == 0 {
            out.push_str("MD5");
        } else if exact {
            push_plain(&mut out, field(&mut data), quoted);
        } else {
            out.push_str(&String::from_utf8_lossy(field(&mut data)));
        }
        if quoted {
            out.push('"');
        }
        sep = if kind & 0x80 != 0 { "," } else { ", " };
    }
    if shape & 0x10 == 0 {
        out.push_str(sep);
    }
    out
}

/// Result of `check`.
enum Outcome {
    /// The value was skipped.
    Skipped,
    /// The value is no challenge.
    NoChallenge,
    /// The value is a challenge. Holds the request with the answer.
    Answer(Message),
}

/// Reads `value` as the header of a 401 response, see `answer::check`.
fn check(value: &str) -> Outcome {
    if value.contains(['\r', '\n']) || value.len() > MAX_HEAD_LEN - HEAD_ROOM {
        return Outcome::Skipped;
    }
    let mut wire = BytesMut::new();
    let headers = [("WWW-Authenticate", value)];
    write_response("RTSP/1.0", 401, "Unauthorized", &headers, b"", &mut wire);
    let message = Message::parse(&mut wire);
    let message = message.expect("valid response").expect("complete response");
    answer::check(&message).map_or(Outcome::NoChallenge, Outcome::Answer)
}

/// Check of a built value of the exact form with the scheme `Digest`.
/// `request` is the request with its answer: the `Authorization` header
/// starts with the user name, the realm and the nonce of the value.
fn check_exact(value: &str, request: &Message) {
    // The realm and the nonce are the first two quoted texts. They hold no
    // `"`.
    let mut parts = value.split('"');
    let realm = parts.nth(1).expect("realm");
    let nonce = parts.nth(1).expect("nonce");
    let mut rest = request.header("Authorization").expect("answer");
    let start = [
        "Digest username=\"AirPlay\", realm=\"",
        realm,
        "\", nonce=\"",
        nonce,
        "\"",
    ];
    for part in start {
        rest = rest.strip_prefix(part).expect("realm and nonce");
    }
}

fuzz_target!(|data: &[u8]| {
    if let Ok(value) = str::from_utf8(data) {
        check(value);
    }
    let value = built(data);
    let read = check(&value);
    if data.first().is_some_and(|shape| shape & 3 == 3) {
        match read {
            Outcome::Answer(request) => check_exact(&value, &request),
            Outcome::Skipped => panic!("short value with no line break"),
            Outcome::NoChallenge => panic!("challenge"),
        }
    }
});
