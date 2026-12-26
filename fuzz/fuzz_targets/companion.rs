//! Companion frames and the messages inside them. The input starts with the
//! chunk sizes (see `chunks::split_sizes`). The frames and the error must be
//! the same when the rest comes in chunks as when it comes in one piece.
//! The same holds with encryption on, for the rest as it is and for the
//! plain frames sealed as the device seals them.
#![no_main]

mod chunks;
mod text_payload;

use libfuzzer_sys::fuzz_target;
use ratv_companion::message::{self, Event, Message};
use ratv_companion::{Connection, Error, Frame, pairing, text_input};
use ratv_hap::SharedSecret;

/// Largest frame the fuzz connections accept.
const MAX_FRAME_LEN: usize = 1 << 16;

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
        // `decode_reply` only adds the frame to the error.
        let reply = pairing::decode_reply(frame);
        assert_eq!(reply.ok(), pairing::decode(&frame.payload).ok());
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
