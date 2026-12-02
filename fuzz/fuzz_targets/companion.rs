//! Companion frames and the messages inside them. The input starts with the
//! chunk sizes (see `chunks::split_sizes`). The frames and the error must be
//! the same when the rest comes in chunks as when it comes in one piece.
#![no_main]

mod chunks;

use libfuzzer_sys::fuzz_target;
use ratv_companion::message::{self, Event, Message};
use ratv_companion::{Connection, Error, Frame, pairing, text_input};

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
    for frame in &whole.items {
        let _ = pairing::decode(&frame.payload);
        let Ok(msg) = Message::decode(&frame.payload) else {
            continue;
        };
        let _ = (msg.id(), msg.kind(), msg.xid(), msg.error());
        let _ = Event::parse(&msg);
        let _ = text_input::session(&msg);
        let _ = message::session_start_response(&msg);
        // A volume that is not finite is an error.
        assert!(message::volume_response(&msg).map_or(true, f64::is_finite));
        let _ = message::apps_response(&msg);
        let _ = message::attention_response(&msg);
    }
});
