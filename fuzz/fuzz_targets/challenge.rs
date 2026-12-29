//! Password challenge parser. The input is the value of the
//! `WWW-Authenticate` header of a 401 response. Input that is not UTF-8 or
//! has a line break is skipped: the message parser does not give such a
//! value. Input that makes the head longer than `MAX_HEAD_LEN` is skipped
//! too. A challenge that was taken is answered, see `answer::check`.
#![no_main]

mod answer;

use bytes::BytesMut;
use libfuzzer_sys::fuzz_target;
use ratv_airplay::http::{MAX_HEAD_LEN, Message, write_response};

/// Room for the status line and the header name.
const HEAD_ROOM: usize = 64;

fuzz_target!(|data: &[u8]| {
    let Ok(value) = str::from_utf8(data) else {
        return;
    };
    if value.contains(['\r', '\n']) || value.len() > MAX_HEAD_LEN - HEAD_ROOM {
        return;
    }
    let mut wire = BytesMut::new();
    let headers = [("WWW-Authenticate", value)];
    write_response("RTSP/1.0", 401, "Unauthorized", &headers, b"", &mut wire);
    let message = Message::parse(&mut wire);
    let message = message.expect("valid response").expect("complete response");
    answer::check(&message);
});
