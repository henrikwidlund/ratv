//! Checks allocations on hot paths. A test fails if a change adds
//! allocations. The counter is per thread.

use std::hint::black_box;
use std::net::Ipv4Addr;

use allocation_counter::measure;
use bytes::BytesMut;
use ratv_airplay::datastream::DataStream;
use ratv_airplay::http::{Message, write_response};
use ratv_airplay::rtsp::{Challenge, Session};
use ratv_airplay::{Channel, FrameCipher};

/// One MRP message with a varint length prefix.
const MESSAGES: [u8; 5] = [4, 1, 2, 3, 4];

/// One MRP message of 199 bytes. Data of 15 bytes or more has its length
/// in a separate field of the payload plist.
const LONG_MESSAGES: [u8; 201] = {
    let mut m = [7u8; 201];
    m[0] = 0xC7;
    m[1] = 0x01;
    m
};

/// Measured rounds. Enough to show that the buffers reuse their space.
const ROUNDS: usize = 64;

fn pair() -> (DataStream, DataStream) {
    let (a, b) = ([1; 32], [2; 32]);
    (
        DataStream::new(FrameCipher::new(&a, &b), 1),
        DataStream::new(FrameCipher::new(&b, &a), 1),
    )
}

#[test]
fn frame_cipher() {
    let (a, b) = ([1; 32], [2; 32]);
    let mut sender = FrameCipher::new(&a, &b);
    let mut receiver = FrameCipher::new(&b, &a);
    let plain = [7u8; 3000];
    let mut wire = BytesMut::with_capacity(4096);
    let mut out = BytesMut::with_capacity(4096);
    let mut round = || {
        sender.seal(black_box(&plain), &mut wire);
        receiver.open(&mut wire, &mut out).unwrap();
        assert_eq!(out[..], plain);
        out.clear();
    };
    // The first round moves `wire` to shared storage.
    round();
    let info = measure(|| (0..ROUNDS).for_each(|_| round()));
    assert_eq!(info.count_total, 0, "frame cipher allocated {info:?}");
}

#[test]
fn data_stream_send() {
    let (mut stream, _) = pair();
    let mut round = || {
        stream.send(black_box(&MESSAGES));
        let wire = stream.take_transmit();
        assert!(!wire.is_empty());
        black_box(wire);
    };
    // The first round sizes the buffers and moves `tx` to shared storage.
    round();
    let info = measure(|| (0..ROUNDS).for_each(|_| round()));
    assert_eq!(info.count_total, 0, "data stream send allocated {info:?}");
}

#[test]
fn data_stream_roundtrip() {
    let (mut sender, mut receiver) = pair();
    let mut round = || {
        for messages in [&MESSAGES[..], &LONG_MESSAGES[..]] {
            sender.send(black_box(messages));
            let wire = sender.take_transmit();
            receiver.receive_buffer(4096).extend_from_slice(&wire);
            let data = receiver.poll().unwrap().unwrap();
            assert_eq!(&data[..], messages);
            // The reply to the `sync` message goes back to the sender.
            let reply = receiver.take_transmit();
            assert!(!reply.is_empty());
            sender.receive_buffer(4096).extend_from_slice(&reply);
            assert!(sender.poll().unwrap().is_none());
        }
    };
    // The first round sizes the buffers and moves them to shared storage.
    round();
    let info = measure(|| (0..ROUNDS).for_each(|_| round()));
    assert_eq!(
        info.count_total, 0,
        "data stream roundtrip allocated {info:?}"
    );
}

#[test]
fn data_stream_split_read() {
    let (mut sender, mut receiver) = pair();
    let mut round = || {
        sender.send(black_box(&MESSAGES));
        let wire = sender.take_transmit();
        let (first, second) = wire.split_at(wire.len() / 2);
        receiver.receive_buffer(4096).extend_from_slice(first);
        assert!(receiver.poll().unwrap().is_none());
        receiver.receive_buffer(4096).extend_from_slice(second);
        let data = receiver.poll().unwrap().unwrap();
        assert_eq!(&data[..], MESSAGES);
        // The reply to the `sync` message.
        let reply = receiver.take_transmit();
        assert!(!reply.is_empty());
        black_box(reply);
    };
    // The first round grows `rx` and moves the buffers to shared storage.
    round();
    let info = measure(|| (0..ROUNDS).for_each(|_| round()));
    assert_eq!(info.count_total, 0, "split read allocated {info:?}");
}

#[test]
fn requests_with_a_password() {
    let mut reply = BytesMut::new();
    write_response(
        "RTSP/1.0",
        401,
        "Unauthorized",
        &[("WWW-Authenticate", r#"Digest realm="airplay", nonce="abc""#)],
        b"",
        &mut reply,
    );
    let reply = Message::parse(&mut reply).unwrap().unwrap();
    let mut session = Session::new(Ipv4Addr::LOCALHOST.into(), 1, 2, 3);
    session.set_password(&Challenge::parse(&reply).unwrap(), "secret");
    let mut channel = Channel::new();
    // CSeq and `Authorization` value of the one queued request.
    let sent = |channel: &mut Channel| {
        let request = Message::parse(&mut channel.take_transmit())
            .unwrap()
            .unwrap();
        let value = request.header("Authorization").unwrap().to_owned();
        (request.cseq().unwrap(), value)
    };
    // The first requests size the buffers and move `tx` to shared storage.
    // RECORD has the session URL, the longest URI.
    for _ in 0..ROUNDS {
        session.record(&mut channel);
        assert!(!channel.take_transmit().is_empty());
    }
    session.record(&mut channel);
    let (_, record) = sent(&mut channel);
    session.feedback(&mut channel);
    let (first, feedback) = sent(&mut channel);
    assert!(feedback.contains(r#"uri="/feedback""#), "{feedback}");

    // Reading the requests back allocates, so it is done after the measure.
    let mut wire = BytesMut::with_capacity(ROUNDS * 1024);
    let info = measure(|| {
        // Each request writes another header value than the one before it.
        for _ in 0..ROUNDS {
            session.record(black_box(&mut channel));
            wire.extend_from_slice(&channel.take_transmit());
            session.feedback(black_box(&mut channel));
            wire.extend_from_slice(&channel.take_transmit());
        }
        session.teardown(&mut channel);
        wire.extend_from_slice(&channel.take_transmit());
    });
    assert_eq!(info.count_total, 0, "requests allocated {info:?}");

    // Each measured request has its own CSeq and the answer for its method
    // and URI.
    assert_ne!(record, feedback);
    for round in 0..ROUNDS as u32 {
        let request = Message::parse(&mut wire).unwrap().unwrap();
        assert_eq!(request.cseq(), Some(first + 1 + 2 * round));
        assert_eq!(request.method(), Some("RECORD"));
        assert_eq!(request.header("Authorization"), Some(&record[..]));
        let request = Message::parse(&mut wire).unwrap().unwrap();
        assert_eq!(request.cseq(), Some(first + 2 + 2 * round));
        assert_eq!(request.uri(), Some("/feedback"));
        assert_eq!(request.header("Authorization"), Some(&feedback[..]));
    }
    let teardown = Message::parse(&mut wire).unwrap().unwrap();
    assert_eq!(teardown.method(), Some("TEARDOWN"));
    let value = teardown.header("Authorization").unwrap();
    assert_ne!(value, feedback);
    // Same URI as RECORD, another method.
    assert_eq!(value.len(), record.len());
    assert_ne!(value, record);
    assert!(wire.is_empty());
}

#[test]
fn channel_body_in_parts() {
    const BODY: [u8; 100] = [9; 100];
    let mut sender = Channel::new();
    sender.send_request("POST", "/feedback", "HTTP/1.1", &[], &BODY);
    let wire = sender.take_transmit();
    let body_start = wire.len() - BODY.len();
    let mut receiver = Channel::new();
    // The head and the first body byte: the head is parsed here.
    receiver
        .receive_buffer(0)
        .extend_from_slice(&wire[..=body_start]);
    assert!(receiver.poll_message().unwrap().is_none());
    let info = measure(|| {
        for &byte in &wire[body_start + 1..wire.len() - 1] {
            let before = receiver.receive_buffer(0).len();
            receiver.receive_buffer(1).extend_from_slice(&[byte]);
            assert!(receiver.poll_message().unwrap().is_none());
            assert_eq!(receiver.receive_buffer(0).len(), before + 1);
        }
    });
    assert_eq!(
        info.count_total, 0,
        "polls with a missing body allocated {info:?}"
    );
    receiver
        .receive_buffer(1)
        .extend_from_slice(&wire[wire.len() - 1..]);
    let message = receiver.poll_message().unwrap().unwrap();
    assert_eq!(&message.body()[..], BODY);
    assert_eq!(receiver.receive_buffer(0).len(), 0);
}
