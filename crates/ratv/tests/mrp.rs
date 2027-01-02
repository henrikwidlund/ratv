//! End-to-end tests against a fake AirPlay device on localhost.

#![allow(
    clippy::unwrap_used,
    clippy::disallowed_methods,
    reason = "fake devices may panic and write without a time limit"
)]

include!("support/mrp_device.rs");

use ratv::Argument;

/// Numbers that are not finite, and rates the item does not list, are not
/// sent.
async fn invalid_numbers_not_sent(client: &Client) {
    // Rates are refused as not listed, not for a missing command list.
    assert!(
        client
            .now_playing()
            .borrow()
            .supports(Command::ChangePlaybackRate)
    );
    let invalid = [
        (client.seek(f64::NAN).await, Argument::Position),
        (client.skip(f64::INFINITY).await, Argument::Seconds),
        (client.skip(1e300).await, Argument::Seconds),
        (client.set_playback_rate(f32::NAN).await, Argument::Rate),
        (client.set_rating(f32::NEG_INFINITY).await, Argument::Rating),
    ];
    for (result, field) in invalid {
        let err = result.unwrap_err();
        assert!(
            matches!(err, Error::InvalidArgument(f) if f == field),
            "{err}"
        );
    }
    // The fake device lists only fast forward and rewind rates.
    for rate in [1.5, 1.0] {
        let err = client.set_playback_rate(rate).await.unwrap_err();
        assert!(
            matches!(err, Error::NotListed(Command::ChangePlaybackRate)),
            "{err}"
        );
        assert!(err.is_not_sent());
    }
}

/// A rate the item lists is sent.
#[tokio::test]
async fn listed_rate_sent() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut np = client.now_playing();
    tokio::time::timeout(WAIT_LIMIT, np.wait_for(|n| !n.supported_rates.is_empty()))
        .await
        .unwrap()
        .unwrap();
    client.set_playback_rate(8.0).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    // The last state of a closed connection is not used.
    let err = client.set_playback_rate(8.0).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    let log = device.log.lock().unwrap();
    assert_eq!(log.commands, [Command::ChangePlaybackRate as i32]);
}

/// `text` with each number replaced by `N`, and each `true` or `false` by
/// `B`.
fn shape(text: &str) -> String {
    let text = text.replace("true", "B").replace("false", "B");
    let mut out = String::with_capacity(text.len());
    let mut in_number = false;
    for c in text.chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !in_number {
            out.push('N');
        }
        in_number = c.is_ascii_digit();
    }
    out
}

/// In its own module with no imports, so it uses only `ratv` paths, as a
/// user of the library does.
mod own_message {
    /// Asks for the volume of the output device `uid`.
    pub(super) fn get_volume(uid: &str) -> ratv::mrp::proto::GetVolumeMessage {
        ratv::mrp::proto::GetVolumeMessage {
            output_device_uid: Some(uid.to_owned()),
        }
    }

    /// Sends `msg` and reads the payload of the reply as an `R`.
    pub(super) async fn ask<P, R>(client: &ratv::mrp::Client, msg: &P) -> R
    where
        P: ratv::mrp::Payload,
        R: ratv::mrp::Payload,
    {
        client.request(msg).await.unwrap().payload().unwrap()
    }

    /// The volume in the answer to [`get_volume`].
    pub(super) async fn volume(client: &ratv::mrp::Client, uid: &str) -> Option<f32> {
        let reply: ratv::mrp::proto::GetVolumeResultMessage = ask(client, &get_volume(uid)).await;
        reply.volume
    }
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one session that sends each kind of message"
)]
async fn session() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    assert!(client.is_connected());
    assert_eq!(client.device_info().name, "Fake TV");

    let mut np = client.now_playing();
    tokio::time::timeout(WAIT_LIMIT, np.wait_for(|n| n.title.is_some()))
        .await
        .unwrap()
        .unwrap();
    {
        let n = np.borrow();
        assert_eq!(n.title.as_deref(), Some("Song"));
        assert_eq!(n.state, Some(PlaybackState::Playing));
        assert_eq!(n.app.as_deref(), Some("com.apple.TVMusic"));
        assert_eq!(n.app_name.as_deref(), Some("Music"));
    }

    let mut messages = client.messages();
    client.press(Button::Select).await.unwrap();
    client.command(Command::Pause).await.unwrap();
    client.seek(30.0).await.unwrap();
    invalid_numbers_not_sent(&client).await;
    match client.command(Command::Stop).await.unwrap_err() {
        Error::CommandFailed { send_error, .. } => assert_eq!(send_error, 1),
        other => panic!("unexpected {other}"),
    }
    let err = client.command(Command::NextTrack).await.unwrap_err();
    assert_eq!(
        err.mrp_device_code(),
        Some(mrp::ErrorCodes::UnsupportedOperation as i32)
    );
    match err {
        Error::Mrp(ratv_mrp::Error::Device { code, .. }) => assert_eq!(code, 6),
        other => panic!("unexpected {other}"),
    }
    // Other messages, such as the reply to the details request, can come first.
    tokio::time::timeout(WAIT_LIMIT, async {
        while !messages
            .recv()
            .await
            .unwrap()
            .is::<proto::SendCommandResultMessage>()
        {}
    })
    .await
    .unwrap();
    let art = client.artwork(300, 0).await.unwrap().unwrap();
    assert_eq!(&art.data[..], b"\x89PNG");
    assert_eq!(art.mime_type.as_deref(), Some("image/png"));
    assert_eq!(art.width, Some(300));
    // An own message, sent and read with the types that `ratv` exports.
    assert_eq!(own_message::volume(&client, "UID-1").await, Some(0.3));
    client.set_volume(0.5).await.unwrap();

    // Sent right after DEVICE_INFO, so it is known when connect returns.
    assert_eq!(
        client.volume().borrow().capabilities,
        Some(mrp::VolumeCapabilities(3))
    );
    // Initial volume comes from the replies to the connect requests.
    let mut volume = client.volume();
    let wait = volume.wait_for(|v| v.level.is_some() && v.muted.is_some());
    let v = tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap()
        .clone();
    assert_eq!((v.level, v.muted), (Some(0.3), Some(false)));
    client.set_muted(true).await.unwrap();
    let wait = volume.wait_for(|v| v.muted == Some(true));
    tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap();

    // Output devices: add a speaker, then change its volume.
    client.add_outputs(&["HP-1"]).await.unwrap();
    let wait = volume.wait_for(|v| v.outputs.iter().any(|o| o.uid == "HP-1"));
    let outputs = tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap()
        .outputs
        .clone();
    assert_eq!(outputs[0].name, "Speaker HP-1");
    client.set_output_volume("HP-1", 0.4).await.unwrap();
    let wait = volume.wait_for(|v| v.outputs[0].volume == Some(0.4));
    tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap();
    // The connected device keeps its own volume.
    assert_eq!(volume.borrow().level, Some(0.3));
    client
        .hold(Button::Home, Duration::from_millis(1))
        .await
        .unwrap();

    // The client sends a feedback request every 2 seconds. The connection
    // uses real sockets, so the test waits in real time for the first one.
    let log = &device.log;
    log.wait(|l| l.feedback >= 1 && l.event_acks >= 1).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    // `close` returns after the device closed the control and data
    // connections, so the device has read all that was sent.
    let log = device.log.lock().unwrap();
    assert!(log.teardown);
    assert!(log.control_eof);
    assert_eq!(&log.buttons[..2], &[(1, 0x89, true), (1, 0x89, false)]);
    assert_eq!(
        &log.buttons[2..],
        &[(0x0c, 0x40, true), (0x0c, 0x40, false)]
    );
    assert_eq!(
        log.commands,
        [
            Command::Pause as i32,
            Command::SeekToPlaybackPosition as i32,
            Command::Stop as i32,
            Command::NextTrack as i32
        ]
    );
    assert_eq!(log.volume, Some(0.5));
    assert_eq!(log.event_acks, 1);
}

/// A `Siri` kept over a close gives `Closed`, not `SiriActive`, so
/// `is_closed` is true.
#[tokio::test]
async fn siri_kept_over_close() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    // Recording never starts. `send` and `finish` must still give `Closed`
    // and not wait for recording.
    device.log.lock().unwrap().no_recording = true;
    let mut kept = client.start_siri().await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let err = client.start_siri().await.err().unwrap();
    assert!(matches!(err, Error::Closed), "{err}");
    // The packet size is checked first.
    let err = kept.send(vec![0; 65_536]).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::PacketSize)),
        "{err}"
    );
    // Only the error can be seen here, not the kept packets.
    let err = kept.send(&b"one"[..]).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    let err = kept.finish().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");

    // Also after recording started.
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut siri = client.start_siri().await.unwrap();
    // The device sends the recording state before the answer to a later
    // request, so after this request packets are sent at once.
    client.command(Command::Play).await.unwrap();
    siri.send(&b"one"[..]).await.unwrap();
    device.log.wait(|l| !l.voice.is_empty()).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    for _ in 0..2 {
        let err = siri.send(&b"two"[..]).await.unwrap_err();
        assert!(matches!(err, Error::Closed), "{err}");
    }
}

/// Packets over 65535 bytes are refused, as over Companion.
#[tokio::test]
async fn siri_packet_too_large() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut siri = client.start_siri().await.unwrap();
    let err = siri.send(vec![0; 65_536]).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::PacketSize)),
        "{err}"
    );
    siri.send(vec![0; 65_535]).await.unwrap();
    drop((siri, client));
    device.log.assert_closes(3).await;
}

/// A message over 4 MiB after encoding is refused and not queued. The
/// connection stays open.
#[tokio::test]
async fn message_too_large() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let big = own_message::get_volume(&"x".repeat(4 * 1024 * 1024));
    for err in [
        client.send(&big).await.unwrap_err(),
        client.request(&big).await.unwrap_err(),
    ] {
        assert!(
            matches!(err, Error::InvalidArgument(Argument::MessageSize)),
            "{err}"
        );
        assert!(err.is_too_large() && err.is_not_sent(), "{err}");
    }
    // A request after the refused ones gets its answer.
    own_message::volume(&client, "").await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

#[tokio::test]
async fn siri() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();

    let mut siri = client.start_siri().await.unwrap();
    assert!(matches!(client.start_siri().await, Err(Error::SiriActive)));
    siri.send(&b"one"[..]).await.unwrap();
    siri.send(&b"three"[..]).await.unwrap();
    // Counts and flags, no audio. The values depend on when the device
    // starts to record.
    assert_eq!(
        shape(&format!("{siri:?}")),
        "Siri { packets: N, bytes: N, kept: N, held: B, recording: B, .. }"
    );
    siri.finish().await.unwrap();
    // Dropping releases Siri too. The device is registered once.
    drop(client.start_siri().await.unwrap());
    // Own limit: polls the start once. It can finish or be canceled here.
    // Both release Siri and allow a new start.
    if let Ok(result) = tokio::time::timeout(Duration::ZERO, client.start_siri()).await {
        drop(result.unwrap());
    }
    drop(client.start_siri().await.unwrap());
    // The device reads the last release before the connection closes.
    device.log.wait(|l| l.buttons.len() >= 8).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    assert_eq!(log.voice_devices, 1);
    assert_eq!(log.voice, [(0.0, 3), (320.0, 5)]);
    let siri = [(0x0c, 0x04, true), (0x0c, 0x04, false)];
    assert_eq!(log.buttons, [siri; 4].concat());
}

#[tokio::test]
async fn closed_by_device() {
    let device = start_faulty_device(Fault::DropData).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::Disconnected)),
        "{reason:?}"
    );
    assert!(!client.is_connected());
    let err = client.press(Button::Select).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    let err = client.refresh().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    // Nothing to close any more.
    client.close().await.unwrap();
    // Control and events. The device closed the data connection first.
    device.log.assert_closes(2).await;
    // Only the `Connected` state of the connect: a connection that ends
    // with an error sends no `Disconnected` state.
    let states = device.log.lock().unwrap().connection_states.clone();
    let [connected] = &states[..] else {
        panic!("{states:?}");
    };
    assert_eq!(connected.payload, CONNECTED);
}

#[tokio::test]
async fn closed_without_feedback_answer() {
    let device = start_faulty_device(Fault::NoFeedback).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    // Time moves forward by itself while all tasks wait.
    tokio::time::pause();
    // Own limit: above the 14 s until the client gives up on the feedback
    // answers. The paused clock makes the wait free.
    let reason = tokio::time::timeout(Duration::from_secs(60), client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("feedback"))),
        "{reason:?}"
    );
    // The client closes its connections after `closed` returns, with a time
    // limit. `run_session` wakes this task before that close starts, so the
    // clock runs in real time again before the limit can end. The device can
    // count the last requests after the client has closed.
    tokio::time::resume();
    device.log.wait(|l| l.feedback >= 4).await;
    device.log.assert_closes(3).await;
    // The data connection stayed open, so the device logged each message.
    // Only the `Connected` state of the connect: a connection that ends
    // with an error sends no `Disconnected` state.
    let states = device.log.lock().unwrap().connection_states.clone();
    let [connected] = &states[..] else {
        panic!("{states:?}");
    };
    assert_eq!(connected.payload, CONNECTED);
}

#[tokio::test]
async fn siri_in_task() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    // `Siri` owns a clone of the client, so it can move to another task.
    let mut siri = client.start_siri().await.unwrap();
    tokio::spawn(async move {
        siri.send(&b"one"[..]).await?;
        siri.finish().await
    })
    .await
    .unwrap()
    .unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(reason.is_none(), "{reason:?}");
    let err = client.press(Button::Select).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    // TEARDOWN comes on another connection than the data.
    device
        .log
        .wait(|l| l.teardown && l.buttons.len() >= 2 && !l.voice.is_empty())
        .await;

    let log = device.log.lock().unwrap();
    assert_eq!(log.voice, [(0.0, 3)]);
    // The release is sent before TEARDOWN.
    let siri = [(0x0c, 0x04, true), (0x0c, 0x04, false)];
    assert_eq!(log.buttons, siri);
    assert!(log.teardown);
}

#[tokio::test]
async fn siri_without_audio() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let siri = client.start_siri().await.unwrap();
    assert!(matches!(siri.finish().await, Err(Error::SiriNoAudio)));
    // Siri is released, so a new start works.
    drop(client.start_siri().await.unwrap());
    device.log.wait(|l| l.buttons.len() >= 4).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    assert_eq!(log.voice, []);
    let siri = [(0x0c, 0x04, true), (0x0c, 0x04, false)];
    assert_eq!(log.buttons, [siri; 2].concat());
}

#[tokio::test]
async fn siri_debug_logs() {
    // Runs the Siri debug logs.
    let _ = tracing_subscriber::fmt()
        .with_env_filter("ratv=debug")
        .with_test_writer()
        .try_init();
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut siri = client.start_siri().await.unwrap();
    for _ in 0..10 {
        siri.send(&b"x"[..]).await.unwrap();
    }
    siri.finish().await.unwrap();
    device.log.wait(|l| l.buttons.len() >= 2).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let times: Vec<f64> = log.voice.iter().map(|&(t, _)| t).collect();
    assert_eq!(
        times,
        (0..10).map(|i| f64::from(i * 320)).collect::<Vec<_>>()
    );
    let siri = [(0x0c, 0x04, true), (0x0c, 0x04, false)];
    assert_eq!(log.buttons, siri);
}

#[tokio::test]
async fn volume_not_available() {
    let device = start_device().await;
    device.log.lock().unwrap().no_volume_control = true;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut volume = client.volume();
    let ready = volume.wait_for(|v| v.available == Some(false));
    tokio::time::timeout(WAIT_LIMIT, ready)
        .await
        .unwrap()
        .unwrap();
    drop(volume);
    let err = client.set_volume(0.5).await.unwrap_err();
    assert!(matches!(err, Error::VolumeNotAvailable), "{err}");
    let err = client.set_muted(true).await.unwrap_err();
    assert!(matches!(err, Error::VolumeNotAvailable), "{err}");
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    // Not `VolumeNotAvailable` from the last value, so `is_closed` is true.
    let err = client.set_volume(0.5).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    let err = client.set_muted(true).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
}

/// Message receivers close with the connection, also ones made after it.
#[tokio::test]
async fn messages_close_with_connection() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut before = client.messages();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let closed = tokio::time::timeout(WAIT_LIMIT, async {
        loop {
            if before.recv().await == Err(tokio::sync::broadcast::error::RecvError::Closed) {
                break;
            }
        }
    });
    closed.await.unwrap();
    let mut after = client.messages();
    let after = tokio::time::timeout(WAIT_LIMIT, after.recv()).await;
    assert!(after.unwrap().is_err());
}

/// `AppleTv::set_volume` checks the argument before the volume state.
#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_volume_argument_first() {
    use ratv::{AppleTv, Endpoints};

    let device = start_device().await;
    device.log.lock().unwrap().no_volume_control = true;
    let endpoints = Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = AppleTv::connect(&endpoints, &credentials(), &options())
        .await
        .unwrap();
    let mut volume = tv.volume().unwrap();
    let ready = volume.wait_for(|v| v.available == Some(false));
    tokio::time::timeout(WAIT_LIMIT, ready)
        .await
        .unwrap()
        .unwrap();
    drop(volume);
    let err = tv.set_volume(f32::NAN).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::Volume)),
        "{err}"
    );
    let err = tv.set_volume(0.5).await.unwrap_err();
    assert!(matches!(err, Error::VolumeNotAvailable), "{err}");
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
}

#[tokio::test]
async fn siri_not_recording() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut opts = options();
    opts.timeout = Duration::from_millis(200);
    let client = Client::connect(addr, &credentials(), &opts).await.unwrap();
    device.log.lock().unwrap().no_recording = true;

    // Kept audio has a limit.
    let mut siri = client.start_siri().await.unwrap();
    let mut result = Ok(());
    for _ in 0..2000 {
        result = siri.send(&b"x"[..]).await;
        if result.is_err() {
            break;
        }
    }
    assert!(matches!(result, Err(Error::SiriNotRecording)));
    // The kept audio was dropped, so `finish` gives the same error.
    assert!(matches!(siri.finish().await, Err(Error::SiriNotRecording)));

    // `finish` waits for the timeout.
    let mut siri = client.start_siri().await.unwrap();
    siri.send(&b"x"[..]).await.unwrap();
    // The fake does not record, so the packet is kept.
    assert_eq!(
        format!("{siri:?}"),
        "Siri { packets: 0, bytes: 0, kept: 1, held: true, recording: false, .. }"
    );
    assert!(matches!(siri.finish().await, Err(Error::SiriNotRecording)));
    device.log.wait(|l| l.buttons.len() >= 4).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    assert_eq!(log.voice, []);
    // Both sessions release Siri.
    let siri = [(0x0c, 0x04, true), (0x0c, 0x04, false)];
    assert_eq!(log.buttons, [siri; 2].concat());
}

#[cfg(feature = "opus")]
#[tokio::test]
async fn siri_pcm() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();

    let mut siri = client.start_siri().await.unwrap();
    // 100 + 600 samples: two frames now, the rest padded by `finish`.
    siri.push_pcm(&[100; 100]).await.unwrap();
    siri.push_pcm(&[-100; 600]).await.unwrap();
    siri.finish().await.unwrap();
    // The release comes after the audio.
    device.log.wait(|l| l.buttons.len() >= 2).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let times: Vec<f64> = log.voice.iter().map(|&(t, _)| t).collect();
    assert_eq!(times, [0.0, 320.0, 640.0]);
    assert!(log.voice.iter().all(|&(_, size)| size > 0));
}

/// When the device does not record, `push_pcm` gives up and also drops the
/// samples that do not fill a frame yet. So `finish` fails at once and sends
/// no audio.
#[cfg(feature = "opus")]
#[tokio::test]
async fn siri_pcm_not_recording() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    device.log.lock().unwrap().no_recording = true;

    let mut siri = client.start_siri().await.unwrap();
    // 330 samples per call: the samples that do not fill a frame grow by 10
    // each time, so a frame that is not full is left when the send gives up.
    let mut result = Ok(());
    for _ in 0..2000 {
        result = siri.push_pcm(&[0; 330]).await;
        if result.is_err() {
            break;
        }
    }
    assert!(matches!(result, Err(Error::SiriNotRecording)), "{result:?}");
    // Own limit: shorter than the request timeout. A `finish` that waits for
    // the device to record would end it.
    let finish = tokio::time::timeout(Duration::from_secs(1), siri.finish()).await;
    assert!(
        matches!(finish, Ok(Err(Error::SiriNotRecording))),
        "{finish:?}"
    );
    device.log.wait(|l| l.buttons.len() >= 2).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(device.log.lock().unwrap().voice, []);
}

/// While the device records, encoded packets share one buffer and reuse one
/// voice message, so a push allocates nothing. The counter is per thread.
#[cfg(feature = "opus")]
#[tokio::test]
async fn siri_pcm_allocations() {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use allocation_counter::measure;

    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut siri = client.start_siri().await.unwrap();
    // The device sends the recording state before the answer to a later
    // request, so after this request packets are sent at once.
    client.command(Command::Play).await.unwrap();
    // One frame of 320 samples, as an app sends every 20 ms. Noise gives
    // packets of some size, so the pushes below fill the shared buffer and
    // must reuse it.
    let mut seed = 1u32;
    let pcm: Vec<i16> = (0..320)
        .map(|_| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as i16
        })
        .collect();
    let field = |siri: &mrp::Siri, name: &str| -> usize {
        let text = format!("{siri:?}");
        let rest = &text[text.find(name).unwrap() + name.len()..];
        rest[..rest.find(',').unwrap()].parse().unwrap()
    };
    // The first pushes start the encoder and size the shared buffer and the
    // outbox.
    for packets in 1..=3 {
        siri.push_pcm(&pcm).await.unwrap();
        device.log.wait(|l| l.voice.len() >= packets).await;
    }
    assert_eq!(field(&siri, "packets: "), 3);

    for packets in 4..=250 {
        let info = measure(|| {
            let push = pin!(siri.push_pcm(&pcm));
            // Nothing waits: the packet goes to the outbox at once.
            let poll = push.poll(&mut Context::from_waker(Waker::noop()));
            assert!(matches!(poll, Poll::Ready(Ok(()))));
        });
        assert_eq!(field(&siri, "packets: "), packets);
        assert_eq!(info.count_total, 0, "push_pcm allocated {info:?}");
        // The packet was dropped when it was sent, so the next push reuses
        // the buffer. The wait keeps the outbox from filling.
        device.log.wait(|l| l.voice.len() >= packets).await;
    }
    // The pushes wrote more than the shared buffer holds.
    assert!(field(&siri, "bytes: ") > 2 * 4096, "{siri:?}");
    siri.finish().await.unwrap();
    device.log.wait(|l| l.voice.len() >= 250).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// Over MRP, `ratv::Siri::send` copies the packet into a new `Bytes`, and
/// the send shares it, which adds its reference count: two allocations per
/// send while the device records. The counter is per thread.
#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_siri_send_allocations() {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use allocation_counter::measure;
    use ratv::{AppleTv, Endpoints, Siri};

    let device = start_device().await;
    let endpoints = Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = AppleTv::connect(&endpoints, &credentials(), &options())
        .await
        .unwrap();
    let mut siri = tv.start_siri().await.unwrap();
    assert!(matches!(siri, Siri::Mrp(_)));
    // The device sends the recording state before the answer to a later
    // request, so after this request packets are sent at once.
    tv.mrp().unwrap().command(Command::Play).await.unwrap();
    let packet = [7u8; 40];
    // The first sends size the outbox.
    for packets in 1..=3 {
        siri.send(&packet).await.unwrap();
        device.log.wait(|l| l.voice.len() >= packets).await;
    }
    for packets in 4..=50 {
        let info = measure(|| {
            let send = pin!(siri.send(&packet));
            // Nothing waits: the packet goes to the outbox at once.
            let poll = send.poll(&mut Context::from_waker(Waker::noop()));
            assert!(matches!(poll, Poll::Ready(Ok(()))));
        });
        assert_eq!(info.count_total, 2, "send allocated {info:?}");
        // The packet was sent. The wait keeps the outbox from filling.
        device.log.wait(|l| l.voice.len() >= packets).await;
    }
    siri.finish().await.unwrap();
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert_eq!(log.voice.len(), 50);
    // Each packet, also each measured one, has its own unique identifier
    // and no request identifier.
    let voice = headers_of::<proto::SendVoiceInputMessage>(&log);
    assert_eq!(voice.len(), 50);
    assert!(voice.iter().all(|sent| sent.identifier.is_none()));
    let unique: std::collections::HashSet<&str> = voice
        .iter()
        .map(|sent| sent.unique_identifier.as_deref().unwrap())
        .collect();
    assert_eq!(unique.len(), 50);
    assert!(unique.iter().all(|id| is_upper_uuid(id)), "{unique:?}");
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_siri_without_companion_uses_mrp() {
    use ratv::{AppleTv, Endpoints, Siri};

    let device = start_device().await;
    let endpoints = Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = AppleTv::connect(&endpoints, &credentials(), &options())
        .await
        .unwrap();
    let mut siri = tv.start_siri().await.unwrap();
    assert!(matches!(siri, Siri::Mrp(_)));
    let shared: &Siri = &siri;
    assert!(!shared.ended());
    siri.send(&b"one"[..]).await.unwrap();
    assert_eq!(
        shape(&format!("{siri:?}")),
        "Mrp(Siri { packets: N, bytes: N, kept: N, held: B, recording: B, .. })"
    );
    // MRP sends no level, so `set_gain` changes nothing.
    let before = format!("{siri:?}");
    siri.set_gain(0.25);
    assert_eq!(format!("{siri:?}"), before);
    siri.finish().await.unwrap();
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(device.log.lock().unwrap().voice, [(0.0, 3)]);
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_chapters_and_subtitles() {
    use ratv::{AppleTv, Endpoints};

    let device = start_device().await;
    let endpoints = Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let opts = options();
    let tv = AppleTv::connect(&endpoints, &credentials(), &opts)
        .await
        .unwrap();
    let mut np = tv.now_playing();
    let ready = np.wait_for(|n| n.chapters.len() == 4 && n.subtitle_language.is_some());
    tokio::time::timeout(WAIT_LIMIT, ready)
        .await
        .unwrap()
        .unwrap();
    drop(np);

    // At about 100 s: the app supports `NextChapter`, but not `PreviousChapter`.
    {
        use ratv::mrp::ChapterJump;

        let now = mrp::cocoa_time(std::time::SystemTime::now());
        let np = tv.mrp().unwrap().now_playing();
        let np = np.borrow();
        assert_eq!(np.next_chapter_jump(now), Some(ChapterJump::Command));
        assert_eq!(np.previous_chapter_jump(now), Some(ChapterJump::Seek(60.0)));
    }
    tv.next_chapter().await.unwrap();
    tv.previous_chapter().await.unwrap();
    // Turns off the current track, not only the type.
    tv.disable_subtitles().await.unwrap();
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    // The device logs each command before its answer, so the log is complete.

    let log = device.log.lock().unwrap();
    assert_eq!(
        log.commands,
        [
            Command::NextChapter as i32,
            Command::SeekToPlaybackPosition as i32,
            Command::DisableLanguageOption as i32
        ]
    );
    assert_eq!(log.seeks, [60.0]);
    let archive = &log.language_options[0];
    assert!(archive.windows(6).any(|w| w == b"sub-sv"));
}

/// The app lists only some commands, so the others use another way.
#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_uses_supported_commands() {
    use ratv::{AppleTv, Endpoints};

    let device = start_device().await;
    let endpoints = Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = AppleTv::connect(&endpoints, &credentials(), &options())
        .await
        .unwrap();

    // Playing at about 100 s. The first call waits for the command list.
    let err = tv.set_playback_rate(1.5).await.unwrap_err();
    assert!(
        matches!(err, Error::NotListed(Command::ChangePlaybackRate)),
        "{err}"
    );
    tv.set_playback_rate(8.0).await.unwrap(); // Listed fast forward rate.
    tv.play().await.unwrap(); // Already playing: nothing is sent.
    tv.play_pause().await.unwrap(); // Pause.
    tv.stop().await.unwrap(); // Pause.
    tv.skip(10.0).await.unwrap(); // Seek.
    tv.skip(-10.0).await.unwrap(); // SkipBackward.
    tv.begin_rewind().await.unwrap(); // SkipBackward instead of rewind.
    tv.end_rewind().await.unwrap(); // Nothing.
    // No skip forward either and no Companion: MRP is tried.
    tv.begin_fast_forward().await.unwrap();
    tv.end_fast_forward().await.unwrap();
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    // The device logs each command before its answer, so the log is complete.

    let log = device.log.lock().unwrap();
    assert_eq!(
        log.commands,
        [
            Command::ChangePlaybackRate as i32,
            Command::Pause as i32,
            Command::Pause as i32,
            Command::SeekToPlaybackPosition as i32,
            Command::SkipBackward as i32,
            Command::SkipBackward as i32,
            Command::BeginFastForward as i32,
            Command::EndFastForward as i32,
        ]
    );
    assert!((110.0..111.0).contains(&log.seeks[0]), "{:?}", log.seeks);
}

/// A paused player in the background is sent without its item.
/// One queue request gets it.
#[tokio::test]
async fn paused_item_requested() {
    let device = start_device().await;
    device.log.lock().unwrap().no_item = NoItem::State;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut np = client.now_playing();
    let wait = np.wait_for(|n| n.duration.is_some() && n.chapters.len() == 4);
    tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(np.borrow().state, Some(PlaybackState::Paused));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(device.log.lock().unwrap().item_requests, 1);
}

/// Without a reply to `CLIENT_UPDATES_CONFIG`, the first now playing value
/// comes when the wait for it ends, 0.5 s after connect.
#[tokio::test]
async fn first_value_sent_at_limit() {
    let device = start_device().await;
    device.log.lock().unwrap().no_updates_reply = true;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let start = Instant::now();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut np = client.now_playing();
    tokio::time::timeout(WAIT_LIMIT, np.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(start.elapsed() >= Duration::from_millis(500));
    // On a slow machine, the wait can end before the state arrives.
    let song = np.wait_for(|n| n.title.as_deref() == Some("Song"));
    tokio::time::timeout(WAIT_LIMIT, song)
        .await
        .unwrap()
        .unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// A paused player without its item, and no answer to the item request:
/// the first value comes without the item when the wait for it ends.
#[tokio::test]
async fn first_value_at_limit_without_item_reply() {
    let device = start_device().await;
    {
        let mut log = device.log.lock().unwrap();
        log.no_item = NoItem::State;
        log.no_queue_answer = true;
    }
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let start = Instant::now();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut np = client.now_playing();
    tokio::time::timeout(WAIT_LIMIT, np.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(start.elapsed() >= Duration::from_millis(500));
    // On a slow machine, the wait can end before the state arrives.
    let app = np.wait_for(|n| n.app.is_some());
    tokio::time::timeout(WAIT_LIMIT, app)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(np.borrow().duration, None);
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// `refresh` can return before the first value is sent. The answer is in
/// the first value.
#[tokio::test]
async fn refresh_before_first_value() {
    let device = start_device().await;
    {
        let mut log = device.log.lock().unwrap();
        log.no_item = NoItem::State;
        log.no_updates_reply = true;
    }
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let start = Instant::now();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut np = client.now_playing();
    client.refresh().await.unwrap();
    // Only checked well before the end of the wait, so a slow machine
    // does not fail here.
    let unsent = !np.has_changed().unwrap();
    if start.elapsed() < Duration::from_millis(300) {
        assert!(unsent);
    }
    // On a slow machine, the wait can end before the answer arrives.
    let item = np.wait_for(|n| n.duration.is_some());
    tokio::time::timeout(WAIT_LIMIT, item)
        .await
        .unwrap()
        .unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// A reply without an item does not start another request.
#[tokio::test]
async fn paused_item_requested_once() {
    let device = start_device().await;
    device.log.lock().unwrap().no_item = NoItem::Reply;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    // Subscribed after connect. This works because `#[tokio::test]` runs on
    // one thread, so the task has not read the reply yet.
    let mut messages = client.messages();
    // Waits for the reply. The item request is the only queue request: the
    // player has no item, so no details are asked.
    let reply = tokio::time::timeout(WAIT_LIMIT, async {
        loop {
            let env = messages.recv().await.unwrap();
            if env.is::<proto::SetStateMessage>() && env.identifier().is_some() {
                break env;
            }
        }
    })
    .await
    .unwrap();
    // A new request for the item would be sent while the task handles the
    // reply, so the device reads it before this command.
    client.command(Command::Play).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert_eq!(log.item_requests, 1);
    let [(id, _)] = &log.queue_requests[..] else {
        panic!("{:?}", log.queue_requests);
    };
    assert!(is_upper_uuid(id.as_deref().unwrap()), "{id:?}");
    assert_eq!(reply.identifier(), id.as_deref());
    assert_eq!(client.now_playing().borrow().title, None);
}

/// A refresh asks for the item again. When it returns, now playing has the
/// answer.
#[tokio::test]
async fn refresh_requests_item() {
    let device = start_device().await;
    device.log.lock().unwrap().no_item = NoItem::Reply;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    device.log.wait(|l| l.item_requests >= 1).await;
    // Waits until the empty reply is handled.
    client.refresh().await.unwrap();
    assert_eq!(client.now_playing().borrow().duration, None);
    device.log.lock().unwrap().no_item = NoItem::None;
    client.refresh().await.unwrap();
    assert!(client.now_playing().borrow().duration.is_some());
    assert_eq!(device.log.lock().unwrap().item_requests, 3);
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// An answer without an item clears the known item.
#[tokio::test]
async fn refresh_answer_without_item_clears_it() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    // After a refresh, the item is known.
    client.refresh().await.unwrap();
    assert!(client.now_playing().borrow().duration.is_some());
    let requests = device.log.lock().unwrap().item_requests;
    device.log.lock().unwrap().no_item = NoItem::Reply;
    client.refresh().await.unwrap();
    assert_eq!(client.now_playing().borrow().duration, None);
    // The player then has no item, so the client asks for it once more.
    device.log.wait(|l| l.item_requests >= requests + 2).await;
    assert_eq!(device.log.lock().unwrap().item_requests, requests + 2);
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// An error answer counts as success. A closed connection fails.
#[tokio::test]
async fn refresh_error_answer_and_closed() {
    let device = start_device().await;
    device.log.lock().unwrap().no_item = NoItem::Reply;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    device.log.wait(|l| l.item_requests >= 1).await;
    assert_eq!(client.now_playing().borrow().duration, None);
    {
        let mut l = device.log.lock().unwrap();
        // A normal answer would now bring the item.
        l.no_item = NoItem::None;
        l.fail_queue = true;
    }
    client.refresh().await.unwrap();
    assert_eq!(device.log.lock().unwrap().item_requests, 2);
    assert_eq!(client.now_playing().borrow().duration, None);
    client.close().await.unwrap();
    let err = client.refresh().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    device.log.assert_closes(3).await;
}

/// A queue request without an answer fails with `NoAnswer`, not `Ok`.
#[tokio::test]
async fn refresh_no_answer_fails() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut options = options();
    options.connect_timeout = Some(WAIT_LIMIT);
    // Short, so the request without an answer ends soon.
    options.timeout = Duration::from_millis(300);
    let client = Client::connect(addr, &credentials(), &options)
        .await
        .unwrap();
    device.log.lock().unwrap().no_queue_answer = true;
    let err = client.refresh().await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer(_)), "{err}");
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// Voice message with 64 KiB of audio, to fill the socket buffers.
fn filler() -> proto::SendVoiceInputMessage {
    proto::SendVoiceInputMessage {
        data_block: Some(proto::AudioDataBlock {
            buffer: Some(proto::AudioBuffer {
                contents: Some(vec![0; 64 * 1024].into()),
                ..Default::default()
            }),
            ..Default::default()
        }),
    }
}

/// Time for the fake device to read several MiB, also in a slow debug build.
/// Each client write must still end within its write limit of 10 s.
const DRAIN: Duration = Duration::from_secs(30);

/// Makes the fake device send `out` after it reads the next message.
async fn push(client: &Client, log: &Watched<Log>, out: Vec<u8>) {
    log.lock().unwrap().push = Some(out);
    client.press(Button::Select).await.unwrap();
}

/// The item is requested again when the same player loses it, and when
/// another app becomes active with a state but no item.
#[tokio::test]
async fn missing_item_requested_again() {
    let device = start_device().await;
    let log = &device.log;
    log.lock().unwrap().no_item = NoItem::State;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut np = client.now_playing();
    let has_item = |n: &mrp::NowPlaying| n.duration.is_some();
    let wait = np.wait_for(has_item);
    tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(log.lock().unwrap().item_requests, 1);

    let player_path = |bundle: &str| {
        Some(proto::PlayerPath {
            client: Some(proto::NowPlayingClient {
                bundle_identifier: Some(bundle.into()),
                ..Default::default()
            }),
            ..Default::default()
        })
    };
    // The same player loses its item.
    let lost = proto::SetStateMessage {
        player_path: Some(music_path()),
        playback_queue: Some(proto::PlaybackQueue::default()),
        ..Default::default()
    };
    push(&client, log, mrp(&lost, None, 0)).await;
    log.wait(|l| l.item_requests >= 2).await;
    let wait = np.wait_for(has_item);
    tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(log.lock().unwrap().item_requests, 2);

    // Another app with a paused player and no item.
    let other = "com.example.Video";
    let mut out = mrp(
        &proto::SetNowPlayingClientMessage {
            client: player_path(other).and_then(|p| p.client),
        },
        None,
        0,
    );
    let paused = proto::SetStateMessage {
        player_path: player_path(other),
        playback_state: Some(PlaybackState::Paused as i32),
        ..Default::default()
    };
    out.extend(mrp(&paused, None, 0));
    push(&client, log, out).await;
    let wait = np.wait_for(|n| n.app.as_deref() == Some(other) && n.duration.is_some());
    tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(log.lock().unwrap().item_requests, 3);
}

/// A request that stays in the outbox while the device does not read is
/// removed. Later messages are still sent whole.
#[tokio::test]
async fn request_not_written_is_not_sent() {
    let device = start_device().await;
    let log = &device.log;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut opts = options();
    opts.timeout = Duration::from_millis(300);
    opts.connect_timeout = Some(WAIT_LIMIT);
    let client = Client::connect(addr, &credentials(), &opts).await.unwrap();
    log.lock().unwrap().stop_reading = true;
    // The last message that the device reads.
    client.command(Command::Play).await.unwrap();

    // The task takes it and writes it, but the device does not read it.
    let err = client.command(Command::Pause).await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer(_)), "{err}");
    assert!(!err.is_not_sent());

    // Fills the socket buffers until the task waits in a write.
    let filler = filler();
    let mut written = 0;
    let err = loop {
        // 512 KiB per loop.
        for _ in 0..8 {
            client.send(&filler).await.unwrap();
        }
        let err = client.command(Command::Stop).await.unwrap_err();
        if !matches!(err, Error::NoAnswer(_)) {
            break err;
        }
        written += 1;
        assert!(written < 16, "writes did not wait after 8 MiB");
    };
    assert!(matches!(err, Error::SendTimeout(_)), "{err}");
    assert!(err.is_not_sent());
    assert!(client.is_connected());
    // Queued after the removed request.
    client.press(Button::Menu).await.unwrap();

    log.lock().unwrap().stop_reading = false;
    // Own limit: see `DRAIN`.
    log.wait_within(DRAIN, |l| l.buttons.len() >= 2).await;
    drop(client);
    log.assert_closes(3).await;
    let log = log.lock().unwrap();
    let mut commands = vec![Command::Play as i32, Command::Pause as i32];
    commands.extend(std::iter::repeat_n(Command::Stop as i32, written));
    assert_eq!(log.commands, commands);
    assert_eq!(log.buttons, [(1, 0x86, true), (1, 0x86, false)]);
}

/// A write that the device does not read ends at `write_timeout` and closes
/// the connection.
#[tokio::test]
async fn write_ends_at_the_write_timeout() {
    let device = start_device().await;
    let log = &device.log;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut opts = options();
    opts.timeout = Duration::from_millis(300);
    opts.connect_timeout = Some(WAIT_LIMIT);
    // Not the default, so the test shows that the option is used.
    opts.write_timeout = Duration::from_secs(4);
    let client = Client::connect(addr, &credentials(), &opts).await.unwrap();
    log.lock().unwrap().stop_reading = true;
    // The last message that the device reads.
    client.command(Command::Play).await.unwrap();

    // Fills the socket buffers until the task waits in a write.
    let start = Instant::now();
    let filler = filler();
    for round in 0.. {
        // 512 KiB per loop.
        for _ in 0..8 {
            client.send(&filler).await.unwrap();
        }
        let err = client.command(Command::Stop).await.unwrap_err();
        if matches!(err, Error::SendTimeout(_)) {
            break;
        }
        assert!(matches!(err, Error::NoAnswer(_)), "{err}");
        assert!(round < 16, "writes did not wait after 8 MiB");
    }
    // The write started at most about two `timeout` before this point.
    let waiting = Instant::now();
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::Timeout)),
        "{reason:?}"
    );
    // The write started after `start` and takes 4 s. The default of 10 s
    // would end it later than 8 s after `waiting`.
    assert!(start.elapsed() >= Duration::from_secs(4));
    assert!(waiting.elapsed() < Duration::from_secs(8));
    assert!(!client.is_connected());
    // The device does not read what is left: that can take longer than the
    // client waits for the close.
    log.lock().unwrap().hang_up = true;
    // Control and events. The device reset the data connection.
    log.assert_closes(2).await;
}

/// A request that is still in the outbox when the connection closes was not
/// sent.
#[tokio::test]
async fn request_queued_at_close_is_not_sent() {
    let device = start_device().await;
    let log = &device.log;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut opts = options();
    opts.timeout = Duration::from_millis(300);
    opts.connect_timeout = Some(WAIT_LIMIT);
    let client = Client::connect(addr, &credentials(), &opts).await.unwrap();
    log.lock().unwrap().stop_reading = true;
    // The last message that the device reads.
    client.command(Command::Play).await.unwrap();

    // Fills the socket buffers until the task waits in a write.
    let filler = filler();
    for round in 0.. {
        // 512 KiB per loop.
        for _ in 0..8 {
            client.send(&filler).await.unwrap();
        }
        let err = client.command(Command::Stop).await.unwrap_err();
        if matches!(err, Error::SendTimeout(_)) {
            break;
        }
        assert!(matches!(err, Error::NoAnswer(_)), "{err}");
        assert!(round < 16, "writes did not wait after 8 MiB");
    }

    // `biased` polls the request first, and its first poll queues it.
    let request = client.command(Command::Pause);
    let hang_up = async {
        log.lock().unwrap().hang_up = true;
    };
    let (result, ()) = tokio::join!(biased; request, hang_up);
    let err = result.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    assert!(!client.is_connected());
    // Control and events. The device reset the data connection.
    log.assert_closes(2).await;
}

/// Releases skip the outbox limit. A press that does not fit sends nothing.
#[tokio::test]
async fn release_queued_when_outbox_full() {
    let device = start_device().await;
    let log = &device.log;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    // Boxed, so that its borrow of `client` ends when it is awaited.
    let mut hold = Box::pin(client.hold(Button::Home, Duration::from_millis(50)));
    // Own limit: polls once. Sends the press, then waits in the sleep, which
    // is not polled again here.
    let polled = tokio::time::timeout(Duration::ZERO, &mut hold).await;
    assert!(polled.is_err());
    log.wait(|l| !l.buttons.is_empty()).await;
    log.lock().unwrap().stop_reading = true;
    // The last message that the device reads.
    client.command(Command::Play).await.unwrap();

    // Lets the task write until the socket is full and the write waits.
    // Only then the outbox fills up.
    let filler = filler();
    let mut sent = 0;
    let err = loop {
        match client.send(&filler).await {
            Ok(()) => sent += 1,
            Err(err) => break err,
        }
        assert!(sent < 512, "outbox not full after 32 MiB");
        tokio::task::yield_now().await;
    };
    assert!(matches!(err, Error::QueueFull), "{err}");
    let err = client.press(Button::Menu).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    // The task still waits in the write, so the outbox stays full.
    hold.await.unwrap();

    log.lock().unwrap().stop_reading = false;
    // Own limit: see `DRAIN`.
    log.wait_within(DRAIN, |l| l.buttons.len() >= 2).await;
    assert_eq!(
        log.lock().unwrap().buttons,
        [(0x0c, 0x40, true), (0x0c, 0x40, false)]
    );
    assert!(client.is_connected());
    drop(client);
    log.assert_closes(3).await;
}

#[tokio::test]
async fn failed_setup_sends_teardown() {
    let device = start_faulty_device(Fault::DataPort).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let result = Client::connect(addr, &credentials(), &options()).await;
    // Windows tries a refused connect again for about 2 s. The limit of
    // `options` is well above that.
    assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
    // Control and events. The data port is closed.
    device.log.assert_closes(2).await;
    assert!(device.log.lock().unwrap().teardown);
}

/// A step that gets no answer drops the connections at once, without
/// TEARDOWN, so a new try does not wait.
#[tokio::test]
async fn missing_device_info_drops_connections() {
    let device = start_faulty_device(Fault::DeviceInfo).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut options = options();
    options.timeout = Duration::from_millis(200);
    let result = Client::connect(addr, &credentials(), &options).await;
    assert!(matches!(result, Err(Error::Timeout)));
    assert_dropped(&device.log, 3).await;
}

/// When the device closes the data stream before it answers `DEVICE_INFO`,
/// the connect fails, and the client sends TEARDOWN and closes gracefully.
#[tokio::test]
async fn closed_before_device_info_sends_teardown() {
    let device = start_faulty_device(Fault::CloseAtDeviceInfo).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let result = Client::connect(addr, &credentials(), &options()).await;
    assert!(matches!(result, Err(Error::Disconnected)), "{result:?}");
    // Control and events. The device closed the data connection first.
    device.log.assert_closes(2).await;
    assert!(device.log.lock().unwrap().teardown);
}

/// Volume and mute messages use the output device UID of the last device
/// info, as the volume state does.
#[tokio::test]
async fn volume_uses_uid_of_last_device_info() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let mut volume = client.volume();
    let ready = volume.wait_for(|v| v.level.is_some() && v.muted.is_some());
    tokio::time::timeout(WAIT_LIMIT, ready)
        .await
        .unwrap()
        .unwrap();
    client.set_volume(0.6).await.unwrap();

    // The device joins a group.
    let mut messages = client.messages();
    let mut info = proto::DeviceInfoMessage {
        name: "Fake TV".into(),
        device_uid: Some("UID-1".into()),
        cluster_id: Some("GROUP-1".into()),
        ..Default::default()
    };
    push_device_info(&client, &device.log, &mut messages, &info).await;
    client.set_volume(0.7).await.unwrap();
    client.set_muted(true).await.unwrap();
    device.log.wait(|l| l.volume_uids.len() == 3).await;
    assert_eq!(
        device.log.lock().unwrap().volume_uids,
        ["UID-1", "GROUP-1", "GROUP-1"]
    );
    // The fake answers with the UID of the request. The volume state takes
    // the group UID as its own.
    let changed = volume.wait_for(|v| v.level == Some(0.7) && v.muted == Some(true));
    tokio::time::timeout(WAIT_LIMIT, changed)
        .await
        .unwrap()
        .unwrap();
    drop(volume);

    // The device leaves the group.
    info.cluster_id = None;
    push_device_info(&client, &device.log, &mut messages, &info).await;
    client.set_volume(0.8).await.unwrap();
    device.log.wait(|l| l.volume_uids.len() == 4).await;
    assert_eq!(
        device.log.lock().unwrap().volume_uids,
        ["UID-1", "GROUP-1", "GROUP-1", "UID-1"]
    );

    // A device info without a UID: nothing is sent.
    info.device_uid = None;
    push_device_info(&client, &device.log, &mut messages, &info).await;
    let err = client.set_volume(0.9).await.unwrap_err();
    assert!(matches!(err, Error::Protocol(_)), "{err}");
    let err = client.set_muted(false).await.unwrap_err();
    assert!(matches!(err, Error::Protocol(_)), "{err}");

    // With a UID again.
    info.device_uid = Some("UID-1".into());
    push_device_info(&client, &device.log, &mut messages, &info).await;
    client.set_volume(0.5).await.unwrap();
    device.log.wait(|l| l.volume_uids.len() == 5).await;
    assert_eq!(device.log.lock().unwrap().volume_uids[4], "UID-1");
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// After a device info with another output device UID, the client asks for
/// the level, the mute state and the capabilities of that UID. The same UID
/// and a missing UID cause no query.
#[tokio::test]
async fn volume_asked_again_after_uid_change() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let mut volume = client.volume();
    let wait_level = async |volume: &mut tokio::sync::watch::Receiver<mrp::Volume>, level| {
        tokio::time::timeout(WAIT_LIMIT, volume.wait_for(|v| v.level == Some(level)))
            .await
            .unwrap()
            .unwrap();
    };
    wait_level(&mut volume, 0.3).await;
    // The three queries for each UID, in the order they are sent.
    let queries = |uids: &[&str]| -> Vec<(&str, String)> {
        let kinds = ["level", "muted", "capabilities"];
        uids.iter()
            .flat_map(|uid| kinds.map(|kind| (kind, (*uid).to_owned())))
            .collect()
    };
    device.log.wait(|l| l.volume_queries.len() == 3).await;
    assert_eq!(
        device.log.lock().unwrap().volume_queries,
        queries(&["UID-1"])
    );

    // The device joins a group.
    let mut messages = client.messages();
    let mut info = proto::DeviceInfoMessage {
        name: "Fake TV".into(),
        device_uid: Some("UID-1".into()),
        cluster_id: Some("GROUP-1".into()),
        ..Default::default()
    };
    push_device_info(&client, &device.log, &mut messages, &info).await;
    device.log.wait(|l| l.volume_queries.len() == 6).await;
    wait_level(&mut volume, 0.45).await;

    // The same UID again. A query would reach the fake before the mute
    // message, because the task sends it first.
    push_device_info(&client, &device.log, &mut messages, &info).await;
    client.set_muted(true).await.unwrap();
    device.log.wait(|l| l.volume_uids.len() == 1).await;
    assert_eq!(
        device.log.lock().unwrap().volume_queries,
        queries(&["UID-1", "GROUP-1"])
    );

    // No UID, then the UID of the device: one query, for that UID.
    info.cluster_id = None;
    info.device_uid = None;
    push_device_info(&client, &device.log, &mut messages, &info).await;
    info.device_uid = Some("UID-1".into());
    push_device_info(&client, &device.log, &mut messages, &info).await;
    device.log.wait(|l| l.volume_queries.len() == 9).await;
    wait_level(&mut volume, 0.3).await;
    client.set_muted(false).await.unwrap();
    device.log.wait(|l| l.volume_uids.len() == 2).await;
    assert_eq!(
        device.log.lock().unwrap().volume_queries,
        queries(&["UID-1", "GROUP-1", "UID-1"])
    );
    drop(volume);
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// Makes the fake device send `info`, and waits until the client has
/// applied it.
async fn push_device_info(
    client: &Client,
    log: &Watched<Log>,
    messages: &mut tokio::sync::broadcast::Receiver<Envelope>,
    info: &proto::DeviceInfoMessage,
) {
    push(client, log, mrp(info, None, 0)).await;
    tokio::time::timeout(WAIT_LIMIT, async {
        while !messages
            .recv()
            .await
            .unwrap()
            .is::<proto::DeviceInfoMessage>()
        {}
    })
    .await
    .unwrap();
}

/// Waits until the client has dropped `connections` connections of `log`
/// without TEARDOWN and without a graceful close. Allows these plain closes:
/// a connect step that gets no answer drops the connections on purpose, so
/// that a new try does not wait.
async fn assert_dropped(log: &Fake, connections: usize) {
    // The fake checks the closes only when it is dropped, so this is in time.
    log.allow_plain_close();
    log.wait(|l| l.closes.graceful + l.closes.plain >= connections)
        .await;
    let log = log.lock().unwrap();
    assert_eq!(log.closes.graceful, 0);
    assert_eq!(log.closes.plain, connections);
    assert!(!log.teardown);
}

#[tokio::test]
async fn wrong_credentials_fail() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let good = credentials();
    let creds = Credentials::new(
        [1; 32],
        [0; 32].into(),
        good.accessory_id().to_vec(),
        good.client_id().to_vec(),
    );
    let err = Client::connect(addr, &creds, &options()).await.unwrap_err();
    assert!(err.is_auth(), "{err}");
    // The control connection.
    device.log.assert_closes(1).await;
}

#[tokio::test]
async fn connection_refused() {
    let refused = RefusedPort::new().await;
    let addr = refused.addr;
    // Windows tries a refused connect again for about 2 s. The limit of
    // `options` is well above that.
    let result = Client::connect(addr, &credentials(), &options()).await;
    assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
}

#[tokio::test]
async fn connect_timeout_limits_setup_steps() {
    let device = start_faulty_device(Fault::DeviceInfo).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut options = options();
    options.timeout = Duration::from_secs(30);
    options.connect_timeout = Some(Duration::from_millis(200));
    let start = Instant::now();
    let result = Client::connect(addr, &credentials(), &options).await;
    assert!(matches!(result, Err(Error::Timeout)));
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_dropped(&device.log, 3).await;
}

#[tokio::test]
async fn other_device_fails() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let good = credentials();
    let creds = Credentials::new(
        *good.accessory_ltpk(),
        CLIENT_SEED.into(),
        b"other".to_vec(),
        good.client_id().to_vec(),
    );
    let err = Client::connect(addr, &creds, &options()).await.unwrap_err();
    assert!(err.is_other_device(), "{err}");
    assert!(!err.is_auth(), "{err}");
    // The control connection.
    device.log.assert_closes(1).await;
}

#[tokio::test]
async fn stalled_connect_starts_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Fake::default();
    spawn_fake(&log, {
        let log = log.clone();
        async move {
            // The first connection gets no answer.
            let (_silent, _) = listener.accept().await.unwrap();
            let (s, _) = listener.accept().await.unwrap();
            run_device(s, log, Fault::None).await;
        }
    });
    let mut options = options();
    options.stall_timeout = Some(Duration::from_millis(200));
    let start = Instant::now();
    let client = Client::connect(addr, &credentials(), &options)
        .await
        .unwrap();
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_millis(200), "{elapsed:?}");
    // Far below the connect limit, also on a slow machine.
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    drop(client);
    log.assert_closes(3).await;
}

/// A setup step after pair-verify that gets no answer starts the connect
/// again. The connections of the first try are dropped at once.
#[tokio::test]
async fn stalled_setup_starts_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (first, second) = (Fake::default(), Fake::default());
    let devices = vec![
        (first.clone(), Fault::DeviceInfo),
        (second.clone(), Fault::None),
    ];
    spawn_fake(&first, serve(listener, devices));
    let mut options = options();
    options.stall_timeout = Some(Duration::from_millis(200));
    let client = Client::connect(addr, &credentials(), &options)
        .await
        .unwrap();
    // Control, events and data.
    assert_dropped(&first, 3).await;
    drop(client);
    second.assert_closes(3).await;
}

/// RECORD that gets no answer starts the connect again. The connections of
/// the first try are dropped at once.
#[tokio::test]
async fn stalled_record_starts_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (first, second) = (Fake::default(), Fake::default());
    let devices = vec![
        (first.clone(), Fault::Record),
        (second.clone(), Fault::None),
    ];
    spawn_fake(&first, serve(listener, devices));
    let mut options = options();
    options.stall_timeout = Some(Duration::from_millis(200));
    let client = Client::connect(addr, &credentials(), &options)
        .await
        .unwrap();
    // Control and events. The data connection was not made.
    assert_dropped(&first, 2).await;
    drop(client);
    second.assert_closes(3).await;
}

/// A closed MRP connects again without the refused Companion, and the
/// refused error is kept.
#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_connects_missing_protocol() {
    use ratv::{AppleTv, Endpoints, Key, Protocol};

    let refused = RefusedPort::new().await;
    let companion = refused.addr;
    let first = start_device().await;
    let mut endpoints = Endpoints::new(
        Some(companion),
        Some(format!("127.0.0.1:{}", first.port).parse().unwrap()),
    );
    // Windows tries a refused connect again for about 2 s. The limit of
    // `options` is well above that.
    let opts = options();
    let tv = AppleTv::connect(&endpoints, &credentials(), &opts)
        .await
        .unwrap();
    let err = tv.connect_error(Protocol::Companion).unwrap();
    assert!(err.is_refused(), "{err:?}");
    assert!(tv.connect_error(Protocol::Mrp).is_none());
    assert!(!tv.is_open(Protocol::Companion));
    assert!(tv.is_open(Protocol::Mrp));

    // Companion is still refused: fails, and MRP stays connected.
    let err = tv
        .connect_missing(&endpoints, &credentials(), &opts)
        .await
        .unwrap_err();
    assert!(err.is_refused(), "{err:?}");
    assert!(tv.mrp().unwrap().is_connected());

    // No endpoint for the missing protocol.
    let no_companion = Endpoints::new(None, endpoints.airplay);
    let err = tv
        .connect_missing(&no_companion, &credentials(), &opts)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::NoEndpoints));

    // MRP closes, so both are missing. Only MRP connects again, on a new port.
    tv.mrp().unwrap().close().await.unwrap();
    first.log.assert_closes(3).await;
    assert!(!tv.is_open(Protocol::Mrp));
    // Calls on the closed protocol give `Closed`.
    for err in [
        tv.seek(1.0).await.unwrap_err(),
        tv.set_muted(true).await.unwrap_err(),
        tv.press(Key::Select).await.unwrap_err(),
        tv.artwork(0, 0).await.unwrap_err(),
        tv.set_volume(0.5).await.unwrap_err(),
        tv.begin_fast_forward().await.unwrap_err(),
        tv.end_fast_forward().await.unwrap_err(),
        tv.play_pause().await.unwrap_err(),
        tv.next_chapter().await.unwrap_err(),
        tv.start_siri().await.err().unwrap(),
    ] {
        assert!(matches!(err, Error::Closed), "{err}");
    }
    let second = start_device().await;
    endpoints.airplay = Some(format!("127.0.0.1:{}", second.port).parse().unwrap());
    let new = tv
        .connect_missing(&endpoints, &credentials(), &opts)
        .await
        .unwrap()
        .unwrap();
    assert!(new.is_connected());
    assert!(new.is_open(Protocol::Mrp));
    assert!(!tv.is_connected());
    assert!(new.connect_error(Protocol::Companion).unwrap().is_refused());
    assert!(new.connect_error(Protocol::Mrp).is_none());
    new.press(Key::Select).await.unwrap();
    new.close().await.unwrap();
    second.log.assert_closes(3).await;
    assert_eq!(second.log.lock().unwrap().buttons[0], (1, 0x89, true));
}

/// The app lists `SkipBackward` but not `BeginRewind`, so rewind skips.
#[cfg(feature = "companion")]
#[tokio::test]
async fn rewind_end_after_failed_skip() {
    use ratv::{AppleTv, Endpoints};

    let refused = RefusedPort::new().await;
    let companion = refused.addr;
    let endpoints = |device: &Device| {
        Endpoints::new(
            Some(companion),
            Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
        )
    };
    // Windows tries a refused connect again for about 2 s. The limit of
    // `options` is well above that.
    let opts = options();

    // After a skip that worked, the end does nothing, also when closed.
    let device = start_device().await;
    let tv = AppleTv::connect(&endpoints(&device), &credentials(), &opts)
        .await
        .unwrap();
    tv.begin_rewind().await.unwrap();
    tv.mrp().unwrap().close().await.unwrap();
    device.log.assert_closes(3).await;
    tv.end_rewind().await.unwrap();

    // After a failed skip, the end checks again and gives `Closed`.
    let device = start_device().await;
    device.log.lock().unwrap().fail_skip = true;
    let tv = AppleTv::connect(&endpoints(&device), &credentials(), &opts)
        .await
        .unwrap();
    let err = tv.begin_rewind().await.unwrap_err();
    assert!(matches!(err, Error::CommandFailed { .. }), "{err}");
    tv.mrp().unwrap().close().await.unwrap();
    device.log.assert_closes(3).await;
    let err = tv.end_rewind().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
}

/// MRP-only `AppleTv` on a new fake device.
#[cfg(feature = "companion")]
async fn mrp_tv() -> (Device, ratv::AppleTv) {
    let device = start_device().await;
    let endpoints = ratv::Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = ratv::AppleTv::connect(&endpoints, &credentials(), &options())
        .await
        .unwrap();
    (device, tv)
}

/// Only `ChangeRepeatMode` is in the command list, so only `set_repeat` sends.
#[cfg(feature = "companion")]
#[tokio::test]
async fn shuffle_and_repeat_need_listed_command() {
    let (device, tv) = mrp_tv().await;
    let err = tv.set_shuffle(mrp::ShuffleMode::Songs).await.unwrap_err();
    assert!(
        matches!(err, Error::NotListed(Command::ChangeShuffleMode)),
        "{err}"
    );
    let err = tv.cycle_shuffle().await.unwrap_err();
    assert!(
        matches!(err, Error::NotListed(Command::AdvanceShuffleMode)),
        "{err}"
    );
    let err = tv.cycle_repeat().await.unwrap_err();
    assert!(
        matches!(err, Error::NotListed(Command::AdvanceRepeatMode)),
        "{err}"
    );
    tv.set_repeat(mrp::RepeatMode::All).await.unwrap();
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(
        device.log.lock().unwrap().commands,
        [Command::ChangeRepeatMode as i32]
    );
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn now_playing_known_after_first_state() {
    let (device, tv) = mrp_tv().await;
    assert!(tv.wait_now_playing_known(WAIT_LIMIT).await);
    assert!(tv.now_playing_known());
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert!(!tv.now_playing_known());
    assert!(!tv.wait_now_playing_known(Duration::from_secs(1)).await);
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn closed_protocol_names_protocol() {
    use ratv::Protocol;

    let (device, tv) = mrp_tv().await;
    // `biased` polls `closed` first, so it waits before the close starts.
    let closed = tv.closed_protocol();
    let close = async {
        tv.mrp().unwrap().close().await.unwrap();
    };
    let both = async { tokio::join!(biased; closed, close) };
    let (closed, ()) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    let (protocol, reason) = closed.unwrap();
    assert_eq!(protocol, Protocol::Mrp);
    assert!(reason.is_none(), "{reason:?}");
    // No protocol is open.
    let closed = tokio::time::timeout(WAIT_LIMIT, tv.closed_protocol())
        .await
        .unwrap();
    assert!(closed.is_none());
    let reason = tokio::time::timeout(WAIT_LIMIT, tv.closed()).await.unwrap();
    assert!(reason.is_none(), "{reason:?}");
    device.log.assert_closes(3).await;
}

/// On a handle with only MRP, `refresh` brings the item into the now
/// playing value of the handle.
#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_refresh_mrp_only() {
    use ratv::AppleTv;

    let device = start_device().await;
    device.log.lock().unwrap().no_item = NoItem::Reply;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    device.log.wait(|l| l.item_requests >= 1).await;
    let tv = AppleTv::from_clients(None, Some(client), &options()).unwrap();
    // Waits until the empty reply is handled.
    tv.refresh().await.unwrap();
    assert_eq!(tv.now_playing().borrow().duration, None);
    device.log.lock().unwrap().no_item = NoItem::None;
    tv.refresh().await.unwrap();
    assert!(tv.now_playing().borrow().duration.is_some());
    // The connect request and two refreshes.
    assert_eq!(device.log.lock().unwrap().item_requests, 3);
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
}

#[cfg(feature = "companion")]
#[tokio::test]
async fn from_clients_uses_given_client() {
    use ratv::{AppleTv, Protocol};

    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    assert_eq!(client.own_output_uid(), Some("UID-1"));
    let tv = AppleTv::from_clients(None, Some(client), &options()).unwrap();
    assert!(tv.is_open(Protocol::Mrp));
    assert!(!tv.is_open(Protocol::Companion));
    assert!(tv.connect_error(Protocol::Mrp).is_none());
    // Without a Companion client, only MRP is asked.
    let requests = device.log.lock().unwrap().item_requests;
    tv.refresh().await.unwrap();
    assert_eq!(device.log.lock().unwrap().item_requests, requests + 1);
    tv.pause().await.unwrap();
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(device.log.lock().unwrap().commands, [Command::Pause as i32]);
    let err = AppleTv::from_clients(None, None, &options()).unwrap_err();
    assert!(matches!(err, Error::NoEndpoints), "{err}");
}

/// `AppleTv` playback calls wait for the command list at most
/// `state_wait` after the MRP connect, also when the handle is made later
/// with `from_clients`.
#[cfg(feature = "companion")]
#[tokio::test]
async fn from_clients_waits_from_mrp_connect() {
    use ratv::AppleTv;

    let mut options = options();
    // Long, so that the two cases differ clearly, also on a slow machine.
    options.state_wait = Duration::from_secs(2);
    // Plays on a new device that sends no command list, so playback calls wait.
    let play = async |sleep: Duration| {
        let device = start_device().await;
        device.log.lock().unwrap().late_commands = true;
        let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
        let client = Client::connect(addr, &credentials(), &options)
            .await
            .unwrap();
        // Real time, because the connection uses real sockets. The state wait
        // under test counts from the connect.
        tokio::time::sleep(sleep).await;
        let tv = AppleTv::from_clients(None, Some(client), &options).unwrap();
        let start = Instant::now();
        tv.play().await.unwrap();
        let waited = start.elapsed();
        tv.close().await.unwrap();
        device.log.assert_closes(3).await;
        assert_eq!(device.log.lock().unwrap().commands, [Command::Play as i32]);
        waited
    };

    let waited = play(Duration::ZERO).await;
    assert!(waited >= Duration::from_millis(1500), "{waited:?}");
    let waited = play(options.state_wait).await;
    assert!(waited < Duration::from_secs(1), "{waited:?}");
}

/// Without a command list, no rate is sent.
#[tokio::test]
async fn rate_not_listed_without_commands() {
    let device = start_device().await;
    device.log.lock().unwrap().late_commands = true;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let mut np = client.now_playing();
    let state = np.wait_for(|n| n.app.is_some());
    tokio::time::timeout(WAIT_LIMIT, state)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(client.now_playing().borrow().commands, []);
    let err = client.set_playback_rate(1.0).await.unwrap_err();
    assert!(
        matches!(err, Error::NotListed(Command::ChangePlaybackRate)),
        "{err}"
    );
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(device.log.lock().unwrap().commands, []);
}

/// Connects to a fake device that sends the command list only with the 404
/// answer to `SkipForward`, `Stop` or `BeginRewind`.
#[cfg(feature = "companion")]
async fn late_commands_device() -> (Device, ratv::AppleTv) {
    let device = start_device().await;
    device.log.lock().unwrap().late_commands = true;
    let endpoints = ratv::Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = ratv::AppleTv::connect(&endpoints, &credentials(), &options())
        .await
        .unwrap();
    (device, tv)
}

/// The command list comes with the 404 answer. It does not list `SkipForward`
/// or `Stop`, but lists seeking and `Pause`, so `skip` seeks and `stop` pauses.
#[cfg(feature = "companion")]
#[tokio::test]
async fn commands_come_late() {
    // Each device waits the full state wait time, so both run at once.
    let ((skip_device, skip_tv), (stop_device, stop_tv)) =
        tokio::join!(late_commands_device(), late_commands_device());
    let (skipped, stopped) = tokio::join!(skip_tv.skip(5.0), stop_tv.stop());
    skipped.unwrap();
    stopped.unwrap();
    skip_tv.close().await.unwrap();
    stop_tv.close().await.unwrap();
    skip_device.log.assert_closes(3).await;
    stop_device.log.assert_closes(3).await;
    let log = skip_device.log.lock().unwrap();
    assert_eq!(
        log.commands,
        [
            Command::SkipForward as i32,
            Command::SeekToPlaybackPosition as i32
        ]
    );
    // The item plays from 100 s.
    assert!(log.seeks[0] >= 105.0, "{:?}", log.seeks);
    assert_eq!(
        stop_device.log.lock().unwrap().commands,
        [Command::Stop as i32, Command::Pause as i32]
    );
}

/// Companion is refused, so `AppleTv` uses only MRP.
#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_falls_back_to_mrp() {
    use ratv::{AppleTv, Endpoints, Key};

    let device = start_device().await;
    let refused = RefusedPort::new().await;
    let companion = refused.addr;
    let endpoints = Endpoints::new(
        Some(companion),
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let opts = options();
    let tv = AppleTv::connect(&endpoints, &credentials(), &opts)
        .await
        .unwrap();
    assert!(tv.companion().is_none());
    assert!(tv.mrp().is_some());

    tv.press(Key::Select).await.unwrap();
    tv.press(Key::TopMenu).await.unwrap();
    tv.pause().await.unwrap();
    tv.seek(10.0).await.unwrap();
    for seconds in [f64::NAN, 1e300] {
        assert!(matches!(
            tv.skip(seconds).await,
            Err(Error::InvalidArgument(Argument::Seconds))
        ));
    }
    tv.set_volume(0.25).await.unwrap();
    assert!(matches!(
        tv.turn_on().await,
        Err(Error::NotConnected(ratv::Protocol::Companion))
    ));
    assert!(matches!(
        tv.launch_app("x").await,
        Err(Error::NotConnected(ratv::Protocol::Companion))
    ));
    assert!(matches!(
        tv.control_center().await,
        Err(Error::NotConnected(ratv::Protocol::Companion))
    ));
    assert!(tv.is_connected());
    tv.clone().close().await.unwrap();
    let reason = tokio::time::timeout(WAIT_LIMIT, tv.closed()).await.unwrap();
    assert!(reason.is_none(), "{reason:?}");
    assert!(!tv.is_connected());
    // The device counts each close after the end of its stream, so it has
    // handled all data, also `set_volume`, which has no answer.
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    assert_eq!(log.buttons[0], (1, 0x89, true));
    assert_eq!(log.buttons[2], (0x0c, 0x60, true));
    // Only the two presses: `control_center` sent no button event.
    assert_eq!(log.buttons.len(), 4);
    assert_eq!(
        log.commands,
        [
            Command::Pause as i32,
            Command::SeekToPlaybackPosition as i32
        ]
    );
    assert_eq!(log.volume, Some(0.25));
    assert!(log.teardown);
}

/// Both endpoints fail: the first error is returned.
#[cfg(feature = "companion")]
#[tokio::test]
async fn apple_tv_fails_when_nothing_connects() {
    use ratv::{AppleTv, Endpoints};

    let refused = RefusedPort::new().await;
    let addr = refused.addr;
    let endpoints = Endpoints::new(Some(addr), Some(addr));
    // Windows tries a refused connect again for about 2 s. The limit of
    // `options` is well above that.
    let err = AppleTv::connect(&endpoints, &credentials(), &options())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Io(_)));
}

#[tokio::test]
async fn pairing() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let device = tokio::spawn(pair_device(listener));
    let mut options = PairOptions::default();
    options.name = "Test Remote".into();
    options.client_id = Some("client-9".into());
    let creds = mrp::pair(addr, &options)
        .await
        .unwrap()
        .finish(PIN)
        .await
        .unwrap();
    assert_eq!(creds.accessory_id(), DEVICE_ID);
    assert_eq!(creds.client_id(), b"client-9");
    assert_eq!(
        *creds.accessory_ltpk(),
        SigningKey::from_bytes(&DEVICE_LTSK)
            .verifying_key()
            .to_bytes()
    );

    let (controller, names) = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    let controller = controller.unwrap();
    assert_eq!(controller.id, b"client-9");
    // pin-start and the three pair-setup requests carry the name.
    assert_eq!(names, ["Test Remote"; 4]);
    let metadata = controller.metadata.unwrap();
    let meta = ratv_codec::opack::decode(&metadata).unwrap();
    assert_eq!(
        meta.get("name").and_then(ratv_codec::opack::Value::as_str),
        Some("Test Remote")
    );
}

#[tokio::test]
async fn pairing_with_wrong_pin_fails() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Fake::default();
    spawn_fake(&log, pair_device(listener));
    let prompt = mrp::pair(addr, &PairOptions::default()).await.unwrap();
    let err = prompt.finish("0000").await.unwrap_err();
    assert!(
        matches!(
            err,
            Error::Hap(ratv_hap::Error::Device(
                ratv_hap::DeviceError::Authentication
            ))
        ),
        "{err}"
    );
}

/// A PIN that is not only digits is refused before pair-setup step M3 is
/// sent.
#[tokio::test]
async fn pairing_with_invalid_pin_sends_nothing() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let device = tokio::spawn(pair_device(listener));
    let prompt = mrp::pair(addr, &PairOptions::default()).await.unwrap();
    let err = prompt.finish("12a4").await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::Pin)),
        "{err}"
    );
    let (controller, names) = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    assert!(controller.is_none());
    // Only pin-start and pair-setup M1.
    assert_eq!(names.len(), 2);
}

/// A device that shows no PIN pairs with its AirPlay password as the
/// secret. A password of digits only is used as it is.
#[tokio::test]
async fn pairing_with_password() {
    for password in ["hunter2-airplay", "12345678"] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let device = tokio::spawn(pair_device_with(listener, password));
        let mut options = PairOptions::default();
        options.name = "Test Remote".into();
        options.client_id = Some("client-9".into());
        let creds = mrp::pair(addr, &options)
            .await
            .unwrap()
            .finish_with_password(&ratv::SecretString::from(password))
            .await
            .unwrap();
        assert_eq!(creds.accessory_id(), DEVICE_ID, "{password}");
        assert_eq!(creds.client_id(), b"client-9", "{password}");

        let (controller, names) = tokio::time::timeout(WAIT_LIMIT, device)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(controller.unwrap().id, b"client-9", "{password}");
        // pin-start and the three pair-setup requests carry the name.
        assert_eq!(names, ["Test Remote"; 4], "{password}");
    }
}

#[tokio::test]
async fn pairing_with_wrong_password_fails() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Fake::default();
    spawn_fake(&log, pair_device_with(listener, "hunter2-airplay"));
    let prompt = mrp::pair(addr, &PairOptions::default()).await.unwrap();
    let err = prompt
        .finish_with_password(&ratv::SecretString::from("hunter2-airplaY"))
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::Hap(ratv_hap::Error::Device(
                ratv_hap::DeviceError::Authentication
            ))
        ),
        "{err}"
    );
    assert!(err.is_auth());
}

/// An empty password is refused before pair-setup step M3 is sent.
#[tokio::test]
async fn pairing_with_empty_password_sends_nothing() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let device = tokio::spawn(pair_device_with(listener, "hunter2-airplay"));
    let prompt = mrp::pair(addr, &PairOptions::default()).await.unwrap();
    let err = prompt
        .finish_with_password(&ratv::SecretString::from(""))
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::Password)),
        "{err}"
    );
    let (controller, names) = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    assert!(controller.is_none());
    // Only pin-start and pair-setup M1.
    assert_eq!(names.len(), 2);
}

/// Status 403 for a request of the pairing start is `AccessDenied`. The
/// request after it is not sent.
#[tokio::test]
async fn pairing_start_refused_with_status_403() {
    let start = ["/pair-pin-start", "/pair-setup"];
    for at in 0..start.len() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let device = tokio::spawn(pair_device_refusing(listener, at, 403));
        let err = mrp::pair(addr, &PairOptions::default()).await.unwrap_err();
        assert!(
            matches!(err, Error::Airplay(ratv_airplay::Error::AccessDenied)),
            "{at}: {err:?}"
        );
        assert!(err.is_access_denied(), "{at}");
        assert!(err.is_rejected(), "{at}");
        let uris = tokio::time::timeout(WAIT_LIMIT, device)
            .await
            .unwrap()
            .unwrap();
        // The refused request is the last one: no pair-setup M3.
        assert_eq!(uris, start[..=at], "{at}");
    }
}

/// Another error status for a request of the pairing start stays that
/// status.
#[tokio::test]
async fn pairing_start_refused_with_status_500() {
    let start = ["/pair-pin-start", "/pair-setup"];
    for at in 0..start.len() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let device = tokio::spawn(pair_device_refusing(listener, at, 500));
        let err = mrp::pair(addr, &PairOptions::default()).await.unwrap_err();
        assert!(
            matches!(err, Error::Airplay(ratv_airplay::Error::Status(500))),
            "{at}: {err:?}"
        );
        let uris = tokio::time::timeout(WAIT_LIMIT, device)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(uris, start[..=at], "{at}");
    }
}

/// Status 403 for pair-setup M3, after the PIN, stays status 403.
#[tokio::test]
async fn pairing_m3_refused_with_status_403() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let device = tokio::spawn(pair_device_refusing(listener, 2, 403));
    let prompt = mrp::pair(addr, &PairOptions::default()).await.unwrap();
    let err = prompt.finish(PIN).await.unwrap_err();
    assert!(
        matches!(err, Error::Airplay(ratv_airplay::Error::Status(403))),
        "{err:?}"
    );
    let uris = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    // pin-start and pair-setup M1 and M3.
    assert_eq!(uris, ["/pair-pin-start", "/pair-setup", "/pair-setup"]);
}

#[tokio::test]
async fn hold_released_when_canceled() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let hold = client.hold(Button::Home, Duration::from_secs(10));
    // Drops the hold after the device has read the press.
    tokio::select! {
        biased;
        () = device.log.wait(|l| !l.buttons.is_empty()) => {}
        result = hold => panic!("hold ended: {result:?}"),
    }
    device.log.wait(|l| l.buttons.len() >= 2).await;
    // Down, then up from the dropped future.
    assert_eq!(
        device.log.lock().unwrap().buttons,
        [(0x0c, 0x40, true), (0x0c, 0x40, false)]
    );
    drop(client);
    device.log.assert_closes(3).await;
}

/// A `ButtonHold` sends the release with `release` and when dropped.
#[tokio::test]
async fn button_hold_released_by_release_and_drop() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let hold = client.button_down(Button::Home).await.unwrap();
    assert_eq!(hold.button(), Button::Home);
    hold.release().await.unwrap();
    let hold = client.button_down(Button::Home).await.unwrap();
    drop(hold);
    device.log.wait(|l| l.buttons.len() >= 4).await;
    let down = (0x0c, 0x40, true);
    let up = (0x0c, 0x40, false);
    assert_eq!(device.log.lock().unwrap().buttons, [down, up, down, up]);
    drop(client);
    device.log.assert_closes(3).await;
}

/// The release from a dropped `ButtonHold` skips the outbox limit.
#[tokio::test]
async fn button_hold_released_when_outbox_full() {
    let device = start_device().await;
    let log = &device.log;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let hold = client.button_down(Button::Home).await.unwrap();
    log.wait(|l| !l.buttons.is_empty()).await;
    log.lock().unwrap().stop_reading = true;
    // The last message that the device reads.
    client.command(Command::Play).await.unwrap();
    // Lets the task write until the socket is full and the write waits.
    // Only then the outbox fills up.
    let filler = filler();
    let mut sent = 0;
    let err = loop {
        match client.send(&filler).await {
            Ok(()) => sent += 1,
            Err(err) => break err,
        }
        assert!(sent < 512, "outbox not full after 32 MiB");
        tokio::task::yield_now().await;
    };
    assert!(matches!(err, Error::QueueFull), "{err}");
    drop(hold);
    log.lock().unwrap().stop_reading = false;
    // Own limit: see `DRAIN`.
    log.wait_within(DRAIN, |l| l.buttons.len() >= 2).await;
    assert_eq!(
        log.lock().unwrap().buttons,
        [(0x0c, 0x40, true), (0x0c, 0x40, false)]
    );
    drop(client);
    log.assert_closes(3).await;
}

/// A `ButtonHold` keeps the connection open after the other clones are
/// dropped. Its drop sends the release before the connection closes.
#[tokio::test]
async fn button_hold_keeps_connection() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap();
    let hold = client.button_down(Button::Home).await.unwrap();
    drop(client);
    let teardown = device.log.wait(|l| l.teardown);
    // Own limit: a teardown that must not come. Without the clone in the
    // hold, the drop would end the session at once.
    let waited = tokio::time::timeout(Duration::from_millis(100), teardown).await;
    assert!(waited.is_err());
    drop(hold);
    device.log.assert_closes(3).await;
    assert!(device.log.lock().unwrap().teardown);
    assert_eq!(
        device.log.lock().unwrap().buttons,
        [(0x0c, 0x40, true), (0x0c, 0x40, false)]
    );
}

/// Connect and pairing with a time limit of zero fail before they connect.
/// So does a connect with an empty AirPlay password.
#[tokio::test]
async fn zero_time_limits_are_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let invalid = |result: Result<_, Error>, argument: Argument| match result {
        Err(Error::InvalidArgument(a)) if a == argument => {}
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("connected"),
    };
    let mut o = options();
    o.timeout = Duration::ZERO;
    invalid(
        Client::connect(addr, &credentials(), &o).await,
        Argument::Timeout,
    );
    let mut o = options();
    o.connect_timeout = Some(Duration::ZERO);
    invalid(
        Client::connect(addr, &credentials(), &o).await,
        Argument::ConnectTimeout,
    );
    let mut o = options();
    o.stall_timeout = Some(Duration::ZERO);
    invalid(
        Client::connect(addr, &credentials(), &o).await,
        Argument::StallTimeout,
    );
    let mut o = options();
    o.write_timeout = Duration::ZERO;
    invalid(
        Client::connect(addr, &credentials(), &o).await,
        Argument::WriteTimeout,
    );
    invalid(
        Client::connect(addr, &credentials(), &options_with_password("")).await,
        Argument::Password,
    );
    let mut p = PairOptions::default();
    p.timeout = Duration::ZERO;
    match mrp::pair(addr, &p).await {
        Err(Error::InvalidArgument(Argument::Timeout)) => {}
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("paired"),
    }
    // A name with a line break would add a header line to the request.
    let mut p = PairOptions::default();
    p.name = "TV\r\nX-Other: 1".into();
    match mrp::pair(addr, &p).await {
        Err(Error::InvalidArgument(Argument::Name)) => {}
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("paired"),
    }
    // Own limit: a connect that must not come. A connect by the
    // calls above is done before they return, so this finds it.
    let accepted = tokio::time::timeout(Duration::from_millis(50), listener.accept()).await;
    assert!(accepted.is_err(), "connected");
}

/// `device_id` is sent as `deviceID` and `macAddress`. Without it, the id
/// made from the credentials is sent, the same on each connect.
#[tokio::test]
async fn device_id_is_sent() {
    // The fake device takes one connection.
    let connect = async |options: &ClientOptions| {
        let device = start_device().await;
        let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
        let client = Client::connect(addr, &credentials(), options)
            .await
            .unwrap();
        client.close().await.unwrap();
        device.log.assert_closes(3).await;
        let ids = device.log.lock().unwrap().device_ids.clone();
        let [ids] = ids.try_into().unwrap();
        ids
    };
    let mut options = options();
    options.device_id = Some(ratv::MacAddress([0x0A, 0x1B, 0x2C, 0x3D, 0x4E, 0x5F]));
    let given = "0A:1B:2C:3D:4E:5F".to_owned();
    assert_eq!(connect(&options).await, (given.clone(), given.clone()));

    options.device_id = None;
    let (id, mac) = connect(&options).await;
    assert_eq!(id, mac);
    assert_ne!(id, given);
    let parsed: ratv::MacAddress = id.parse().unwrap();
    assert_eq!(parsed.to_string(), id);
    // Locally administered, unicast.
    assert_eq!(parsed.0[0] & 0x03, 0x02);
    assert_eq!(connect(&options).await, (id.clone(), id));
}

/// Connects a client to `device`.
async fn connect_to(device: &Device) -> Client {
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    Client::connect(addr, &credentials(), &options())
        .await
        .unwrap()
}

/// `close` ends the session and closes the control, event and data
/// connections gracefully.
#[tokio::test]
async fn close_is_graceful() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert!(device.log.lock().unwrap().teardown);
}

/// Dropping the last clone ends the session and closes the connections
/// gracefully, as `close` does. Data that was queued before is sent first.
#[tokio::test]
async fn drop_of_last_clone_is_graceful() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let clone = client.clone();
    drop(client);
    clone.button(Button::Menu, true).await.unwrap();
    clone.button(Button::Menu, false).await.unwrap();
    drop(clone);
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert!(log.teardown);
    assert_eq!(log.buttons.len(), 2);
}

/// With only MRP, `Key::Mute` sends the MRP button `Mute`, and `Key::Power`,
/// which has no MRP button, sends nothing.
#[cfg(feature = "companion")]
#[tokio::test]
async fn mute_and_power_keys_with_only_mrp() {
    use ratv::{AppleTv, Endpoints, Key, Protocol};

    let device = start_device().await;
    let endpoints = Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = AppleTv::connect(&endpoints, &credentials(), &options())
        .await
        .unwrap();
    let err = tv.press(Key::Power).await.unwrap_err();
    assert!(
        matches!(err, Error::NotConnected(Protocol::Companion)),
        "{err}"
    );
    tv.press(Key::Mute).await.unwrap();
    tv.close().await.unwrap();
    // The device counts each close after the end of its stream, so it has
    // handled the button events, which have no answer.
    device.log.assert_closes(3).await;
    assert_eq!(
        device.log.lock().unwrap().buttons,
        [(0x0c, 0xe2, true), (0x0c, 0xe2, false)]
    );
}

/// With only MRP, `app_details` fails and sends nothing: it needs Companion.
#[cfg(feature = "companion")]
#[tokio::test]
async fn app_details_with_only_mrp() {
    let device = start_device().await;
    let tv = mrp_only_tv(&device).await;
    let err = tv.app_details(0).await.unwrap_err();
    assert!(
        matches!(err, Error::NotConnected(ratv::Protocol::Companion)),
        "{err}"
    );
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// Handle with only MRP on `device`.
#[cfg(feature = "companion")]
async fn mrp_only_tv(device: &Device) -> ratv::AppleTv {
    let client = connect_to(device).await;
    ratv::AppleTv::from_clients(None, Some(client), &options()).unwrap()
}

/// With only MRP, `click` sends the down and the up event of the MRP
/// button, and `Ok` means that they were queued.
#[cfg(feature = "companion")]
#[tokio::test]
async fn click_with_only_mrp_is_a_press() {
    let device = start_device().await;
    let tv = mrp_only_tv(&device).await;
    tv.click(ratv::Key::Select).await.unwrap();
    tv.close().await.unwrap();
    // The device counts each close after the end of its stream, so it has
    // handled the button events, which have no answer.
    device.log.assert_closes(3).await;
    assert_eq!(
        device.log.lock().unwrap().buttons,
        [(1, 0x89, true), (1, 0x89, false)]
    );
}

/// With only MRP, `click(Key::Home)` sends the MRP button `Home` down and
/// up.
#[cfg(feature = "companion")]
#[tokio::test]
async fn click_home_with_only_mrp() {
    let device = start_device().await;
    let tv = mrp_only_tv(&device).await;
    tv.click(ratv::Key::Home).await.unwrap();
    tv.close().await.unwrap();
    // The device counts each close after the end of its stream, so it has
    // handled the button events, which have no answer.
    device.log.assert_closes(3).await;
    assert_eq!(
        device.log.lock().unwrap().buttons,
        [(0x0c, 0x40, true), (0x0c, 0x40, false)]
    );
}

/// With only MRP, `click` of `Key::Power`, which has no MRP button, fails
/// with `NotConnected(Companion)` and sends nothing.
#[cfg(feature = "companion")]
#[tokio::test]
async fn click_of_companion_only_key_with_only_mrp() {
    let device = start_device().await;
    let tv = mrp_only_tv(&device).await;
    let err = tv.click(ratv::Key::Power).await.unwrap_err();
    assert!(
        matches!(err, Error::NotConnected(ratv::Protocol::Companion)),
        "{err}"
    );
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(device.log.lock().unwrap().buttons, []);
}

/// A `Siri` holds a clone: the connection stays open until it is finished.
/// Then the drop of its clone closes gracefully.
#[tokio::test]
async fn drop_after_siri_is_graceful() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let mut siri = client.start_siri().await.unwrap();
    drop(client);
    siri.send(&b"one"[..]).await.unwrap();
    siri.finish().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert!(log.teardown);
    assert_eq!(log.voice, [(0.0, 3)]);
    assert_eq!(log.buttons, [(0x0c, 0x04, true), (0x0c, 0x04, false)]);
}

/// The fake sees a socket that is dropped without a graceful close, and a
/// `Fake` with such a close panics when it is dropped.
#[tokio::test]
async fn a_dropped_socket_is_a_plain_close_for_the_fake() {
    let Device { port, log } = start_device().await;
    let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    drop(socket);
    log.wait(|l| l.closes.plain == 1).await;
    assert_eq!(log.graceful(), 0);
    let dropped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(log)));
    assert!(dropped.is_err(), "the fake did not see the plain close");
}

/// Connects `AppleTv` over MRP only to a fake device whose item is paused at
/// 100 s, with a length of 240 s.
#[cfg(feature = "companion")]
async fn paused_device(options: &ClientOptions) -> (Device, ratv::AppleTv) {
    let device = start_device().await;
    device.log.lock().unwrap().paused = true;
    let endpoints = ratv::Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = ratv::AppleTv::connect(&endpoints, &credentials(), options)
        .await
        .unwrap();
    (device, tv)
}

/// While paused, skips seek. Fast skips build on the last target, until a
/// key, `play` or a failed seek ends the chain. After a seek, the next skip
/// builds on its target. The fake device does not change its position, as
/// when the device reports the seeks late. Each step of a chain is one
/// loopback round trip, well within the 3 s of a chain.
#[cfg(feature = "companion")]
#[tokio::test]
async fn paused_skips_seek() {
    use ratv::Key;

    let (device, tv) = paused_device(&options()).await;
    // Clones share the chain.
    let clone = tv.clone();
    tv.skip(10.0).await.unwrap();
    clone.skip(10.0).await.unwrap();
    tv.skip(10.0).await.unwrap();
    // A key can move the position: the next skip starts from the report.
    tv.press(Key::Select).await.unwrap();
    tv.skip(10.0).await.unwrap();
    // So can `play`, here sent as the play/pause key.
    tv.play().await.unwrap();
    tv.skip(10.0).await.unwrap();
    // A seek starts the chain at its target.
    tv.seek(50.0).await.unwrap();
    tv.skip(-10.0).await.unwrap();
    // A failed seek ends the chain.
    let seek = Command::SeekToPlaybackPosition as i32;
    device.log.lock().unwrap().not_supported.push(seek);
    let err = tv.skip(10.0).await.unwrap_err();
    assert!(matches!(err, Error::CommandFailed { .. }), "{err}");
    device.log.lock().unwrap().not_supported.clear();
    tv.skip(10.0).await.unwrap();
    // Clamped to the length.
    tv.skip(1000.0).await.unwrap();
    // The app lists `SkipBackward` but not `BeginRewind`, so rewind skips
    // 10 s and builds on the chain too.
    for _ in 0..2 {
        tv.begin_rewind().await.unwrap();
        tv.end_rewind().await.unwrap();
    }
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    assert!(
        log.commands.iter().all(|&c| c == seek),
        "{:?}",
        log.commands
    );
    assert_eq!(
        log.seeks,
        [
            110.0, 120.0, 130.0, 110.0, 110.0, 50.0, 40.0, 50.0, 110.0, 240.0, 230.0, 220.0
        ]
    );
}

/// While paused, a chapter call that seeks starts the chain at the chapter
/// start, as `seek` does. The app does not list `PreviousChapter`, and the
/// position 100 s is in the chapter that starts at 60 s. A chapter call that
/// sends the command ends the chain.
#[cfg(feature = "companion")]
#[tokio::test]
async fn paused_chapter_seek_starts_chain() {
    let (device, tv) = paused_device(&options()).await;
    tv.previous_chapter().await.unwrap();
    tv.skip(10.0).await.unwrap();
    // The app lists `NextChapter`: the next skip starts from the report.
    tv.next_chapter().await.unwrap();
    tv.skip(10.0).await.unwrap();
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let seek = Command::SeekToPlaybackPosition as i32;
    assert_eq!(
        log.commands,
        [seek, seek, Command::NextChapter as i32, seek]
    );
    assert_eq!(log.seeks, [60.0, 70.0, 110.0]);
}

/// With the option off, or for an app in `skip_only_apps`, a skip while
/// paused sends the skip.
#[cfg(feature = "companion")]
#[tokio::test]
async fn paused_skips_can_be_turned_off() {
    let mut off = options();
    off.seek_skips_while_paused = false;
    let mut skip_only = options();
    skip_only.skip_only_apps = vec!["com.apple.TVMusic".into()];
    for options in [off, skip_only] {
        let (device, tv) = paused_device(&options).await;
        tv.skip(-10.0).await.unwrap();
        tv.close().await.unwrap();
        device.log.assert_closes(3).await;
        let log = device.log.lock().unwrap();
        assert_eq!(log.commands, [Command::SkipBackward as i32]);
        assert!(log.seeks.is_empty(), "{:?}", log.seeks);
    }
}

/// Down and up event of the `PlayPause` button.
#[cfg(feature = "companion")]
const PLAY_PAUSE_BUTTON: [(u32, u32, bool); 2] = [(0x0c, 0xcd, true), (0x0c, 0xcd, false)];

/// Connects `AppleTv` over MRP only to a fake device where nothing plays.
#[cfg(feature = "companion")]
async fn idle_device(options: &ClientOptions) -> (Device, ratv::AppleTv) {
    let device = start_device().await;
    device.log.lock().unwrap().idle = true;
    let endpoints = ratv::Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = ratv::AppleTv::connect(&endpoints, &credentials(), options)
        .await
        .unwrap();
    (device, tv)
}

/// With `play_pause_key_when_nothing_plays`, `play_pause` presses the key
/// when the MRP value has no item, also when it names an app.
#[cfg(feature = "companion")]
#[tokio::test]
async fn play_pause_presses_key_when_nothing_plays() {
    let mut on = options();
    on.play_pause_key_when_nothing_plays = true;
    let (device, tv) = idle_device(&on).await;
    assert!(tv.wait_now_playing_known(WAIT_LIMIT).await);
    tv.play_pause().await.unwrap();

    // An app without an item.
    let client = proto::SetNowPlayingClientMessage {
        client: Some(music_client()),
    };
    device.log.lock().unwrap().push_now = Some(mrp(&client, None, 0));
    let mut np = tv.mrp().unwrap().now_playing();
    tokio::time::timeout(WAIT_LIMIT, np.wait_for(|n| n.app.is_some()))
        .await
        .unwrap()
        .unwrap();
    tv.play_pause().await.unwrap();
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    assert!(log.commands.is_empty(), "{:?}", log.commands);
    assert_eq!(log.buttons, [PLAY_PAUSE_BUTTON, PLAY_PAUSE_BUTTON].concat());
}

/// `play_pause` sends an MRP command when the option is off, and with the
/// option on when the device has an item. The app of the fake lists `Pause`
/// but not `TogglePlayPause`.
#[cfg(feature = "companion")]
#[tokio::test]
async fn play_pause_key_rule_needs_option_and_no_item() {
    let mut on = options();
    on.play_pause_key_when_nothing_plays = true;
    let off = idle_device(&options()).await;
    let device = start_device().await;
    let endpoints = ratv::Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let tv = ratv::AppleTv::connect(&endpoints, &credentials(), &on)
        .await
        .unwrap();
    let cases = [
        (off, Command::TogglePlayPause),
        ((device, tv), Command::Pause),
    ];
    for ((device, tv), command) in cases {
        assert!(tv.wait_now_playing_known(WAIT_LIMIT).await);
        tv.play_pause().await.unwrap();
        tv.close().await.unwrap();
        device.log.assert_closes(3).await;
        let log = device.log.lock().unwrap();
        assert_eq!(log.commands, [command as i32]);
        assert!(log.buttons.is_empty(), "{:?}", log.buttons);
    }
}

/// Before MRP sent its first value, `play_pause` sends the MRP command,
/// also with the option on. The fake does not answer the updates request,
/// so the first value comes 0.5 s after the connect.
#[cfg(feature = "companion")]
#[tokio::test]
async fn play_pause_key_rule_needs_first_value() {
    let mut on = options();
    on.play_pause_key_when_nothing_plays = true;
    // No wait for the command list.
    on.state_wait = Duration::from_millis(1);
    let device = start_device().await;
    {
        let mut log = device.log.lock().unwrap();
        log.idle = true;
        log.no_updates_reply = true;
    }
    let endpoints = ratv::Endpoints::new(
        None,
        Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
    );
    let start = Instant::now();
    let tv = ratv::AppleTv::connect(&endpoints, &credentials(), &on)
        .await
        .unwrap();
    tv.play_pause().await.unwrap();
    // Only checked well before the first value, so a slow machine does not
    // fail here.
    let early = start.elapsed() < Duration::from_millis(300);
    tv.close().await.unwrap();
    device.log.assert_closes(3).await;
    if early {
        let log = device.log.lock().unwrap();
        assert_eq!(log.commands, [Command::TogglePlayPause as i32]);
        assert!(log.buttons.is_empty(), "{:?}", log.buttons);
    }
}

/// Payload of a `SET_CONNECTION_STATE` message with the state `Connected`
/// (2) and no other field.
const CONNECTED: [u8; 2] = [0x08, 0x02];

/// Payload of a `SET_CONNECTION_STATE` message with the state
/// `Disconnected` (3) and no other field.
const DISCONNECTED: [u8; 2] = [0x08, 0x03];

/// True if `text` is a UUID as iOS writes it: 36 characters, with hex
/// digits in upper case and a hyphen at 8, 13, 18 and 23.
fn is_upper_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'A'..=b'F').contains(&b),
        })
}

/// Type and identifiers of each message of type `P` that the fake device
/// got.
fn headers_of<P: Payload>(log: &Log) -> Vec<Sent> {
    let sent = log.headers.iter().filter(|sent| sent.kind == P::TYPE);
    sent.cloned().collect()
}

/// Fails unless `sent` has a request identifier and a unique identifier
/// that are different UUIDs in upper case.
fn assert_request_header(sent: &Sent) {
    let id = sent.identifier.as_deref().unwrap();
    let unique = sent.unique_identifier.as_deref().unwrap();
    assert!(is_upper_uuid(id), "{sent:?}");
    assert!(is_upper_uuid(unique), "{sent:?}");
    assert_ne!(id, unique);
}

/// Waits until the now playing value names the app `bundle`. The player
/// path of that value is stored by then.
async fn wait_app(client: &Client, bundle: &str) {
    let mut np = client.now_playing();
    let app = np.wait_for(|n| n.app.as_deref() == Some(bundle));
    tokio::time::timeout(WAIT_LIMIT, app)
        .await
        .unwrap()
        .unwrap();
}

/// The client message of [`music_client`] as a player path carries it:
/// without `now_playing_visibility`.
fn kept_music_client() -> proto::NowPlayingClient {
    proto::NowPlayingClient {
        now_playing_visibility: None,
        ..music_client()
    }
}

/// Fails unless `origin` is the origin of a player path: type 2
/// (`Custom`), the name of the fake device, an identifier above 0, and no
/// other field. Returns the identifier.
fn assert_origin(origin: Option<&proto::Origin>) -> i32 {
    let origin = origin.unwrap();
    let identifier = origin.identifier.unwrap();
    assert!(identifier > 0, "{origin:?}");
    let expected = proto::Origin {
        r#type: Some(2),
        display_name: Some("Fake TV".into()),
        identifier: Some(identifier),
        ..Default::default()
    };
    assert_eq!(*origin, expected);
    identifier
}

/// Fails unless `path` names the app that the fake device sends at connect
/// and its named player. Returns the identifier of the origin.
fn assert_music_path(path: Option<&proto::PlayerPath>) -> i32 {
    let path = path.unwrap();
    assert_eq!(path.client, Some(kept_music_client()));
    assert_eq!(path.player, Some(music_player()));
    assert_origin(path.origin.as_ref())
}

/// Fails unless `request` has the fields of each queue request: field 13
/// true and a `requestID`, and no caching policy (15), label (16) or legacy
/// flag (17).
fn assert_queue_request_fields(request: &proto::PlaybackQueueRequestMessage) {
    assert_eq!(
        request.return_content_item_assets_in_user_completion,
        Some(true)
    );
    let request_id = request.request_id.as_deref().unwrap();
    assert!(is_upper_uuid(request_id), "{request_id}");
    assert_eq!(request.caching_policy, None);
    assert_eq!(request.label, None);
    assert_eq!(request.is_legacy_now_playing_info_request, None);
}

/// Each message of a connect, a button press, a command and a `send` has
/// its own unique identifier. A request also has a request identifier. A
/// button event and a message sent with `send` have none.
#[tokio::test]
async fn messages_carry_uuid_identifiers() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    client.press(Button::Select).await.unwrap();
    client.command(Command::Play).await.unwrap();
    // An own message. The fake device does not answer it.
    let own = proto::GetStateMessage::default();
    client.send(&own).await.unwrap();
    client.close().await.unwrap();
    // The device counts each close after the end of its stream, so it has
    // handled all messages.
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let mut seen = std::collections::HashSet::new();
    for sent in &log.headers {
        let unique = sent.unique_identifier.as_deref().unwrap();
        assert!(is_upper_uuid(unique), "{sent:?}");
        assert!(seen.insert(unique), "{sent:?}");
        if let Some(id) = sent.identifier.as_deref() {
            assert!(is_upper_uuid(id), "{sent:?}");
            assert!(seen.insert(id), "{sent:?}");
        }
    }
    // The requests of the connect, the queue request for the details of
    // the item and the command.
    let keyboard = proto::protocol_message::Type::GetKeyboardSessionMessage as i32;
    let keyboard = log.headers.iter().filter(|sent| sent.kind == keyboard);
    let requests = [
        headers_of::<proto::DeviceInfoMessage>(&log),
        headers_of::<proto::ClientUpdatesConfigMessage>(&log),
        keyboard.cloned().collect(),
        headers_of::<proto::GetVolumeMessage>(&log),
        headers_of::<proto::GetVolumeMutedMessage>(&log),
        headers_of::<proto::GetVolumeControlCapabilitiesMessage>(&log),
        headers_of::<proto::PlaybackQueueRequestMessage>(&log),
        headers_of::<proto::SendCommandMessage>(&log),
    ];
    for sent in &requests {
        let [sent] = &sent[..] else {
            panic!("{sent:?}");
        };
        assert_request_header(sent);
    }
    // `Connected` and `Disconnected`, the button down and up, and the own
    // message.
    let no_answer = [
        (headers_of::<proto::SetConnectionStateMessage>(&log), 2),
        (headers_of::<proto::SendButtonEventMessage>(&log), 2),
        (headers_of::<proto::GetStateMessage>(&log), 1),
    ];
    for (sent, count) in &no_answer {
        assert_eq!(sent.len(), *count, "{sent:?}");
        assert!(sent.iter().all(|s| s.identifier.is_none()), "{sent:?}");
    }
    let messages = requests.iter().map(Vec::len).sum::<usize>() + 5;
    assert_eq!(log.headers.len(), messages, "{:?}", log.headers);
}

/// Two requests at the same time have different identifiers. Each gets its
/// own answer, also when the device answers the second request first.
#[tokio::test]
async fn requests_answered_in_other_order() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    // The device has answered the volume query of the connect.
    let mut volume = client.volume();
    let ready = volume.wait_for(|v| v.level.is_some());
    tokio::time::timeout(WAIT_LIMIT, ready)
        .await
        .unwrap()
        .unwrap();
    drop(volume);
    let mut messages = client.messages();
    device.log.lock().unwrap().swap_answers = true;
    // `biased` polls the first request first, and its first poll queues it.
    let (own, other) = tokio::join!(
        biased;
        own_message::volume(&client, "UID-1"),
        own_message::volume(&client, "HP-1"),
    );
    assert_eq!((own, other), (Some(0.3), Some(0.45)));

    // The answers as the client got them: identifier and volume.
    let mut answers = Vec::new();
    tokio::time::timeout(WAIT_LIMIT, async {
        while answers.len() < 2 {
            let env = messages.recv().await.unwrap();
            if env.is::<proto::GetVolumeResultMessage>() {
                let reply: proto::GetVolumeResultMessage = env.payload().unwrap();
                answers.push((env.identifier().map(str::to_owned), reply.volume));
            }
        }
    })
    .await
    .unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    // The query of the connect, then the two requests.
    let queries = headers_of::<proto::GetVolumeMessage>(&log);
    let [_, first, second] = &queries[..] else {
        panic!("{queries:?}");
    };
    assert_request_header(first);
    assert_request_header(second);
    assert_ne!(first.identifier, second.identifier);
    assert_eq!(
        answers,
        [
            (second.identifier.clone(), Some(0.45)),
            (first.identifier.clone(), Some(0.3))
        ]
    );
}

/// An answer that carries the identifier of the request in lower case is
/// the answer to that request.
#[tokio::test]
async fn lower_case_answer_is_matched() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    device.log.lock().unwrap().lower_case_ids = true;
    let request = own_message::get_volume("UID-1");
    let env = client.request(&request).await.unwrap();
    let reply: proto::GetVolumeResultMessage = env.payload().unwrap();
    assert_eq!(reply.volume, Some(0.3));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    let sent = headers_of::<proto::GetVolumeMessage>(&log).pop().unwrap();
    let id = sent.identifier.unwrap();
    assert!(is_upper_uuid(&id), "{id}");
    assert_eq!(env.identifier(), Some(id.to_lowercase().as_str()));
}

/// A message with an identifier that is not a UUID is no answer to a
/// waiting request. The receivers of `messages` get it.
#[tokio::test]
async fn identifier_that_is_no_uuid_reaches_no_request() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut options = options();
    options.connect_timeout = Some(WAIT_LIMIT);
    // Short, so the request without an answer ends soon.
    options.timeout = Duration::from_millis(300);
    let client = Client::connect(addr, &credentials(), &options)
        .await
        .unwrap();
    device.log.lock().unwrap().no_queue_answer = true;
    let mut messages = client.messages();
    // `biased` polls the request first, and its first poll queues it. So
    // the request waits when the message with the identifier "7" comes.
    let request = client.refresh();
    let message = async {
        let out = mrp(&proto::SendCommandResultMessage::default(), Some("7"), 0);
        device.log.lock().unwrap().push_now = Some(out);
        tokio::time::timeout(WAIT_LIMIT, async {
            loop {
                let env = messages.recv().await.unwrap();
                if env.identifier() == Some("7") {
                    break env;
                }
            }
        })
        .await
        .unwrap()
    };
    let (result, env) = tokio::join!(biased; request, message);
    let err = result.unwrap_err();
    assert!(matches!(err, Error::NoAnswer(_)), "{err}");
    assert!(env.is::<proto::SendCommandResultMessage>());
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// A command carries a new `commandID`, the `sendOptions` field with the
/// value 0 and the options of its value, and no `senderID`.
#[tokio::test]
async fn command_carries_command_id_and_send_options() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    client.command(Command::Play).await.unwrap();
    client.command(Command::Play).await.unwrap();
    client.seek(30.0).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    assert_eq!(
        log.commands,
        [
            Command::Play as i32,
            Command::Play as i32,
            Command::SeekToPlaybackPosition as i32
        ]
    );
    let options = log.command_messages.iter().map(|c| c.options.clone());
    let options: Vec<proto::CommandOptions> = options.map(Option::unwrap).collect();
    for o in &options {
        let command_id = o.command_id.as_deref().unwrap();
        assert!(is_upper_uuid(command_id), "{command_id}");
        // The field is sent, with the value 0.
        assert_eq!(o.send_options, Some(0));
        assert_eq!(o.sender_id, None);
    }
    assert_ne!(options[0].command_id, options[1].command_id);
    assert_ne!(options[1].command_id, options[2].command_id);
    // No other option is set, apart from the position of the seek.
    let rest = |o: &proto::CommandOptions| proto::CommandOptions {
        command_id: None,
        send_options: None,
        ..o.clone()
    };
    assert_eq!(rest(&options[0]), proto::CommandOptions::default());
    let position = proto::CommandOptions {
        playback_position: Some(30.0),
        ..Default::default()
    };
    assert_eq!(rest(&options[2]), position);
}

/// With an active app, a command carries the player path: the origin with
/// the name of the device, the client and the player as the device named
/// them. The origin identifier is the same for the connection.
#[tokio::test]
async fn command_names_the_active_player() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    client.command(Command::Play).await.unwrap();
    client.command(Command::Pause).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let [play, pause] = &log.command_messages[..] else {
        panic!("{:?}", log.command_messages);
    };
    let identifier = assert_music_path(play.player_path.as_ref());
    assert_eq!(assert_music_path(pause.player_path.as_ref()), identifier);
}

/// Without an active app, a command has no player path. It still has its
/// options.
#[tokio::test]
async fn command_without_app_has_no_player_path() {
    let device = start_device().await;
    device.log.lock().unwrap().idle = true;
    let client = connect_to(&device).await;
    client.command(Command::Play).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let [play] = &log.command_messages[..] else {
        panic!("{:?}", log.command_messages);
    };
    assert_eq!(play.command, Some(Command::Play as i32));
    assert_eq!(play.player_path, None);
    assert_eq!(play.options.as_ref().unwrap().send_options, Some(0));
}

/// When the device named an app and sent its state without a player, the
/// player path has an origin and a client, and no player part.
#[tokio::test]
async fn command_without_named_player_has_no_player_part() {
    let device = start_device().await;
    device.log.lock().unwrap().no_player = true;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    client.command(Command::Pause).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let path = log.command_messages[0].player_path.as_ref().unwrap();
    assert_origin(path.origin.as_ref());
    assert_eq!(path.client, Some(kept_music_client()));
    assert_eq!(path.player, None);
}

/// After the device names another app and the now playing value shows it,
/// the next command carries the client of that app, with the same origin.
#[tokio::test]
async fn command_names_the_new_app() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    client.command(Command::Play).await.unwrap();
    push(&client, &device.log, second_app()).await;
    wait_app(&client, "com.example.Video").await;
    client.command(Command::Play).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let [first, second] = &log.command_messages[..] else {
        panic!("{:?}", log.command_messages);
    };
    let identifier = assert_music_path(first.player_path.as_ref());
    let path = second.player_path.as_ref().unwrap();
    assert_eq!(assert_origin(path.origin.as_ref()), identifier);
    assert_eq!(path.client, Some(video_client()));
    // The device named no player of the new app.
    assert_eq!(path.player, None);
}

/// After a second device info with another name, the origin of the player
/// path still has the name of the device info of the connect.
#[tokio::test]
async fn origin_keeps_name_of_first_device_info() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    let mut messages = client.messages();
    let info = proto::DeviceInfoMessage {
        name: "Other TV".into(),
        device_uid: Some("UID-1".into()),
        ..Default::default()
    };
    push_device_info(&client, &device.log, &mut messages, &info).await;
    // A new active app, so the client builds a new path.
    push(&client, &device.log, second_app()).await;
    wait_app(&client, "com.example.Video").await;
    client.command(Command::Play).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let path = log.command_messages[0].player_path.as_ref().unwrap();
    assert_eq!(path.client, Some(video_client()));
    // Checks the name "Fake TV" of the origin.
    assert_origin(path.origin.as_ref());
}

/// A device name of 13 000 bytes makes the player path longer than its
/// limit. With an active app, a command and the queue requests then carry
/// no player path.
#[tokio::test]
async fn long_device_name_gives_no_player_path() {
    let device = start_device().await;
    device.log.lock().unwrap().name = Some("n".repeat(13_000));
    let client = connect_to(&device).await;
    assert_eq!(client.device_info().name.len(), 13_000);
    wait_app(&client, "com.apple.TVMusic").await;
    client.command(Command::Pause).await.unwrap();
    client.refresh().await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let [pause] = &log.command_messages[..] else {
        panic!("{:?}", log.command_messages);
    };
    assert_eq!(pause.command, Some(Command::Pause as i32));
    assert_eq!(pause.player_path, None);
    // The details request of the task, then the item request of `refresh`.
    let [(_, details), (_, item)] = &log.queue_requests[..] else {
        panic!("{:?}", log.queue_requests);
    };
    assert_eq!(details.include_sections, Some(true));
    assert_eq!(details.player_path, None);
    assert_eq!((item.length, item.include_sections), (Some(1), None));
    assert_queue_request_fields(item);
    assert_eq!(item.player_path, None);
}

/// A command message that the caller sends with `request` or `send` is sent
/// as given: without options and without a player path, also with an active
/// app.
#[tokio::test]
async fn own_command_message_is_sent_as_given() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    let msg = proto::SendCommandMessage {
        command: Some(Command::Play as i32),
        options: None,
        player_path: None,
    };
    client.request(&msg).await.unwrap();
    client.send(&msg).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(
        device.log.lock().unwrap().command_messages,
        [msg.clone(), msg]
    );
}

/// A command on a closed connection fails with `Closed` and sends nothing.
#[tokio::test]
async fn command_on_closed_connection_sends_nothing() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let err = client.command(Command::Play).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    let log = device.log.lock().unwrap();
    assert_eq!(log.commands, []);
    assert_eq!(headers_of::<proto::SendCommandMessage>(&log), []);
}

/// The item request for a paused app in the background carries the request
/// fields and the player path of that app. Its answer fills the now playing
/// value.
#[tokio::test]
async fn item_request_names_the_paused_app() {
    let device = start_device().await;
    device.log.lock().unwrap().no_item = NoItem::State;
    let client = connect_to(&device).await;
    let mut np = client.now_playing();
    let item = np.wait_for(|n| n.duration.is_some() && n.chapters.len() == 4);
    tokio::time::timeout(WAIT_LIMIT, item)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(np.borrow().state, Some(PlaybackState::Paused));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let items = log.queue_requests.iter();
    let items: Vec<_> = items.filter(|(_, r)| r.length == Some(1)).collect();
    let [(id, item)] = &items[..] else {
        panic!("{:?}", log.queue_requests);
    };
    assert_eq!(item.artwork_width, None);
    assert_queue_request_fields(item);
    assert_music_path(item.player_path.as_ref());
    // The `requestID` is not the request identifier of the message.
    assert!(is_upper_uuid(id.as_deref().unwrap()), "{id:?}");
    assert_ne!(*id, item.request_id);
}

/// The details request after an item change carries the request fields and
/// the player path.
#[tokio::test]
async fn details_request_carries_request_fields() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let details = |l: &Log| {
        let details = l.queue_requests.iter();
        let details = details.filter(|(_, r)| r.include_sections == Some(true));
        details.map(|(_, r)| r.clone()).collect::<Vec<_>>()
    };
    // The details of the item at connect.
    device.log.wait(|l| details(l).len() == 1).await;
    // The answers would bring the item of the connect back.
    device.log.lock().unwrap().no_queue_answer = true;
    let item = proto::ContentItem {
        identifier: Some("video-2".into()),
        ..Default::default()
    };
    let state = proto::SetStateMessage {
        player_path: Some(music_path()),
        playback_queue: Some(proto::PlaybackQueue {
            location: Some(0),
            content_items: vec![item],
            ..Default::default()
        }),
        ..Default::default()
    };
    push(&client, &device.log, mrp(&state, None, 0)).await;
    device.log.wait(|l| details(l).len() == 2).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let details = details(&device.log.lock().unwrap());
    for request in &details {
        assert_eq!(request.length, Some(10));
        assert_queue_request_fields(request);
        assert_music_path(request.player_path.as_ref());
    }
    assert_ne!(details[0].request_id, details[1].request_id);
}

/// The image request of `artwork` carries the request fields, the player
/// path and the image size.
#[tokio::test]
async fn artwork_request_carries_request_fields() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    let art = client.artwork(300, 0).await.unwrap().unwrap();
    assert_eq!(art.width, Some(300));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let images = log.queue_requests.iter();
    let images: Vec<_> = images.filter(|(_, r)| r.artwork_width.is_some()).collect();
    let [(_, image)] = &images[..] else {
        panic!("{:?}", log.queue_requests);
    };
    // The height -1 keeps the aspect ratio.
    assert_eq!(
        (image.artwork_width, image.artwork_height),
        (Some(300.0), Some(-1.0))
    );
    assert_queue_request_fields(image);
    assert_music_path(image.player_path.as_ref());
}

/// Each `refresh` sends an item request with a new `requestID`, the request
/// fields and the player path.
#[tokio::test]
async fn refresh_requests_have_new_request_ids() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    client.refresh().await.unwrap();
    client.refresh().await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let items = log.queue_requests.iter();
    let items: Vec<_> = items.filter(|(_, r)| r.length == Some(1)).collect();
    let [(_, first), (_, second)] = &items[..] else {
        panic!("{:?}", log.queue_requests);
    };
    for item in [first, second] {
        assert_queue_request_fields(item);
        assert_music_path(item.player_path.as_ref());
    }
    assert_ne!(first.request_id, second.request_id);
}

/// Without an active app, the item request of `refresh` has a `requestID`
/// and no player path.
#[tokio::test]
async fn refresh_without_app_has_no_player_path() {
    let device = start_device().await;
    device.log.lock().unwrap().idle = true;
    let client = connect_to(&device).await;
    client.refresh().await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let [(_, item)] = &log.queue_requests[..] else {
        panic!("{:?}", log.queue_requests);
    };
    assert_eq!(item.length, Some(1));
    assert_queue_request_fields(item);
    assert_eq!(item.player_path, None);
}

/// The set volume and mute messages carry a request identifier and no
/// `details`.
#[tokio::test]
async fn volume_messages_carry_identifiers() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    client.set_volume(0.4).await.unwrap();
    client.set_muted(true).await.unwrap();
    client.set_output_volume("HP-1", 0.6).await.unwrap();
    client.close().await.unwrap();
    // The device counts each close after the end of its stream, so it has
    // handled the three messages.
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let volume = headers_of::<proto::SetVolumeMessage>(&log);
    let mute = headers_of::<proto::SetVolumeMutedMessage>(&log);
    assert_eq!((volume.len(), mute.len()), (2, 1));
    for sent in volume.iter().chain(&mute) {
        assert_request_header(sent);
    }
    let set_volume = |volume, uid: &str| proto::SetVolumeMessage {
        volume: Some(volume),
        output_device_uid: Some(uid.into()),
        details: None,
    };
    assert_eq!(
        log.volume_messages,
        [set_volume(0.4, "UID-1"), set_volume(0.6, "HP-1")]
    );
    let muted = proto::SetVolumeMutedMessage {
        is_muted: Some(true),
        output_device_uid: Some("UID-1".into()),
        details: None,
    };
    assert_eq!(log.mute_messages, [muted]);
}

/// Waits for the next message of type `P` that `messages` gets.
async fn next_message<P: Payload>(
    messages: &mut tokio::sync::broadcast::Receiver<Envelope>,
) -> Envelope {
    tokio::time::timeout(WAIT_LIMIT, async {
        loop {
            let env = messages.recv().await.unwrap();
            if env.is::<P>() {
                break env;
            }
        }
    })
    .await
    .unwrap()
}

/// `set_volume` does not wait for the answer of the device. The answer
/// goes to the receivers of `messages`.
#[tokio::test]
async fn volume_answer_goes_to_messages() {
    let device = start_device().await;
    device.log.lock().unwrap().volume_answer = VolumeAnswer::Success;
    let client = connect_to(&device).await;
    let mut messages = client.messages();
    client.set_volume(0.4).await.unwrap();
    // The call has returned. The device sends only the answer with this
    // type.
    let answer = next_message::<proto::SetVolumeMessage>(&mut messages).await;
    assert_eq!(answer.error_code(), 0);
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    let sent = headers_of::<proto::SetVolumeMessage>(&log);
    let [sent] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_request_header(sent);
    assert_eq!(answer.identifier(), sent.identifier.as_deref());
}

/// An error answer to `set_output_volume` is not returned by the call and
/// does not close the connection.
#[tokio::test]
async fn volume_error_answer_keeps_connection() {
    let device = start_device().await;
    device.log.lock().unwrap().volume_answer = VolumeAnswer::Error(6);
    let client = connect_to(&device).await;
    let mut messages = client.messages();
    client.set_output_volume("HP-1", 0.4).await.unwrap();
    let answer = next_message::<proto::SetVolumeMessage>(&mut messages).await;
    assert_eq!(answer.error_code(), 6);
    assert!(client.is_connected());
    // A later request gets its answer.
    assert_eq!(own_message::volume(&client, "UID-1").await, Some(0.3));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    let sent = headers_of::<proto::SetVolumeMessage>(&log);
    let [sent] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!(answer.identifier(), sent.identifier.as_deref());
}

/// When the device does not answer a mute or set volume message, the call
/// returns `Ok` at once, and a later request works. On a closed connection
/// the calls fail with `Closed`.
#[tokio::test]
async fn volume_calls_do_not_wait_for_an_answer() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    // Own limit: polls the call once. It does not wait for an answer.
    let muted = tokio::time::timeout(Duration::ZERO, client.set_muted(true)).await;
    assert!(matches!(muted, Ok(Ok(()))), "{muted:?}");
    // Own limit: polls the call once. It does not wait for an answer.
    let set = tokio::time::timeout(Duration::ZERO, client.set_volume(0.4)).await;
    assert!(matches!(set, Ok(Ok(()))), "{set:?}");
    assert_eq!(own_message::volume(&client, "UID-1").await, Some(0.3));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    {
        let log = device.log.lock().unwrap();
        assert_eq!(log.mute_messages.len(), 1);
        assert_eq!(log.volume, Some(0.4));
    }
    for result in [
        client.set_volume(0.5).await,
        client.set_muted(false).await,
        client.set_output_volume("HP-1", 0.5).await,
    ] {
        let err = result.unwrap_err();
        assert!(matches!(err, Error::Closed), "{err}");
    }
}

/// Fails unless the fake device got the `Disconnected` state one time, as
/// its last message on the data stream and before TEARDOWN: with a unique
/// identifier, no request identifier, the state 3 and no other field.
fn assert_disconnected_before_teardown(log: &Log) {
    assert!(log.teardown);
    let [connected, disconnected] = &log.connection_states[..] else {
        panic!("{:?}", log.connection_states);
    };
    assert_eq!(connected.payload, CONNECTED);
    assert_eq!(disconnected.payload, DISCONNECTED);
    assert!(!disconnected.after_teardown);
    assert_eq!(disconnected.identifier, None);
    let unique = disconnected.unique_identifier.as_deref().unwrap();
    assert!(is_upper_uuid(unique), "{unique}");
    let last = log.headers.last().unwrap();
    assert_eq!(last.kind, proto::SetConnectionStateMessage::TYPE);
    assert_eq!(last.unique_identifier, disconnected.unique_identifier);
}

/// `close` after a button press: the device gets the button events, then
/// the `Disconnected` state, then TEARDOWN, and the three connections
/// close.
#[tokio::test]
async fn close_sends_disconnected_before_teardown() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    client.press(Button::Select).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    // Before the `Disconnected` state, which is the last message.
    assert_eq!(log.buttons, [(1, 0x89, true), (1, 0x89, false)]);
    assert_disconnected_before_teardown(&log);
}

/// The drop of the last clone sends the `Disconnected` state and then
/// TEARDOWN, as `close` does.
#[tokio::test]
async fn drop_sends_disconnected_before_teardown() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let clone = client.clone();
    drop(client);
    clone.press(Button::Select).await.unwrap();
    drop(clone);
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert_eq!(log.buttons, [(1, 0x89, true), (1, 0x89, false)]);
    assert_disconnected_before_teardown(&log);
}

/// `close` on two clones at the same time sends the `Disconnected` state
/// one time.
#[tokio::test]
async fn close_on_two_clones_sends_disconnected_once() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let clone = client.clone();
    let (first, second) = tokio::join!(client.close(), clone.close());
    first.unwrap();
    second.unwrap();
    device.log.assert_closes(3).await;
    assert_disconnected_before_teardown(&device.log.lock().unwrap());
}

/// `close` with a device that does not read returns after the limit of
/// TEARDOWN and the close. The `Disconnected` state adds no wait.
#[tokio::test]
async fn close_returns_when_device_does_not_read() {
    let device = start_device().await;
    let log = &device.log;
    let client = connect_to(&device).await;
    log.lock().unwrap().stop_reading = true;
    // The last message that the device reads.
    client.command(Command::Play).await.unwrap();
    client.press(Button::Menu).await.unwrap();
    // Own limit: the close takes about 1 s, the limit of TEARDOWN and the
    // close, because the device does not close its data connection. This
    // limit is well above that, and below the write limit of 10 s.
    let closed = tokio::time::timeout(Duration::from_secs(5), client.close()).await;
    closed.unwrap().unwrap();
    assert!(!client.is_connected());
    // The client closed the data connection at its limit, before the
    // device closed it. So the device sees no graceful close of it.
    log.allow_plain_close();
    log.lock().unwrap().stop_reading = false;
    log.wait(|l| l.closes.graceful + l.closes.plain >= 3).await;
    let log = log.lock().unwrap();
    // Control and events, then data.
    assert_eq!((log.closes.graceful, log.closes.plain), (2, 1));
    assert!(log.teardown);
    // The `Disconnected` state was written with the rest of the outbox.
    assert_eq!(log.buttons, [(1, 0x86, true), (1, 0x86, false)]);
    let [_, disconnected] = &log.connection_states[..] else {
        panic!("{:?}", log.connection_states);
    };
    assert_eq!(disconnected.payload, DISCONNECTED);
}

/// The device info of the connect names the client as iOS does, without an
/// application bundle version (field 6) and `supportsExtendedMotion`
/// (field 15). The updates request does not ask for artwork or keyboard
/// updates, and `GET_KEYBOARD_SESSION` is still sent.
#[tokio::test]
async fn connect_sends_device_info_and_updates_request() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let mut options = options();
    options.unique_identifier = Some("UNIQUE-1".into());
    let client = Client::connect(addr, &credentials(), &options)
        .await
        .unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let info = log.device_info.as_ref().unwrap();
    assert_eq!(info.application_bundle_version, None);
    assert_eq!(info.supports_extended_motion, None);
    let expected = proto::DeviceInfoMessage {
        unique_identifier: Some("UNIQUE-1".into()),
        name: options.name.clone(),
        localized_model_name: Some("iPhone".into()),
        system_build_version: Some(options.os_build.clone()),
        application_bundle_identifier: Some("com.apple.mediaremoted".into()),
        protocol_version: Some(1),
        last_supported_message_type: Some(139),
        supports_system_pairing: Some(true),
        allows_pairing: Some(true),
        system_media_application: Some("com.apple.Music".into()),
        supports_acl: Some(true),
        supports_shared_queue: Some(true),
        shared_queue_version: Some(3),
        device_class: Some(proto::device_class::Enum::IPhone as i32),
        logical_device_count: Some(1),
        system_podcast_application: Some("com.apple.podcasts".into()),
        system_books_application: Some("com.apple.iBooks".into()),
        ..Default::default()
    };
    assert_eq!(*info, expected);
    let updates = proto::ClientUpdatesConfigMessage {
        now_playing_updates: Some(true),
        artwork_updates: Some(false),
        volume_updates: Some(true),
        keyboard_updates: Some(false),
        output_device_updates: Some(true),
        system_endpoint_updates: Some(false),
        subscribed_player_paths: Vec::new(),
    };
    assert_eq!(log.updates, Some(updates));
    let keyboard = proto::protocol_message::Type::GetKeyboardSessionMessage as i32;
    let keyboard = log.headers.iter().filter(|sent| sent.kind == keyboard);
    let keyboard: Vec<&Sent> = keyboard.collect();
    let [keyboard] = &keyboard[..] else {
        panic!("{keyboard:?}");
    };
    assert_request_header(keyboard);
}

/// Without artwork updates, an item with an image id still sets
/// `artwork_id`, and `artwork` returns the image.
#[tokio::test]
async fn artwork_id_and_image_without_artwork_updates() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    assert_eq!(client.now_playing().borrow().artwork_id, None);
    // The answer to the details request would bring the item of the connect
    // back, which has no image id.
    device.log.lock().unwrap().no_queue_answer = true;
    let item = proto::ContentItem {
        identifier: Some("video-2".into()),
        metadata: Some(proto::ContentItemMetadata {
            artwork_available: Some(true),
            artwork_identifier: Some("art-1".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let state = proto::SetStateMessage {
        player_path: Some(music_path()),
        playback_queue: Some(proto::PlaybackQueue {
            location: Some(0),
            content_items: vec![item],
            ..Default::default()
        }),
        ..Default::default()
    };
    push(&client, &device.log, mrp(&state, None, 0)).await;
    let mut np = client.now_playing();
    let image_id = np.wait_for(|n| n.artwork_id.as_deref() == Some("art-1"));
    tokio::time::timeout(WAIT_LIMIT, image_id)
        .await
        .unwrap()
        .unwrap();
    drop(np);
    device.log.lock().unwrap().no_queue_answer = false;
    let art = client.artwork(300, 0).await.unwrap().unwrap();
    assert_eq!(&art.data[..], b"\x89PNG");
    assert_eq!(art.mime_type.as_deref(), Some("image/png"));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let updates = device.log.lock().unwrap().updates.clone().unwrap();
    assert_eq!(updates.artwork_updates, Some(false));
}

/// `press` writes both events into the outbox, so it allocates nothing. The
/// counter is per thread, and it counts only while the press is polled.
#[tokio::test]
async fn press_allocations() {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use allocation_counter::measure;

    const SELECT: [(u32, u32, bool); 2] = [(1, 0x89, true), (1, 0x89, false)];
    const MENU: [(u32, u32, bool); 2] = [(1, 0x86, true), (1, 0x86, false)];

    let device = start_device().await;
    let client = connect_to(&device).await;
    // The first presses size the outbox.
    for presses in 1..=3 {
        client.press(Button::Select).await.unwrap();
        device.log.wait(|l| l.buttons.len() >= 2 * presses).await;
    }
    assert_eq!(device.log.lock().unwrap().buttons, [SELECT; 3].concat());

    for presses in 4..=50 {
        let (button, events) = if presses % 2 == 0 {
            (Button::Menu, MENU)
        } else {
            (Button::Select, SELECT)
        };
        let info = measure(|| {
            let press = pin!(client.press(button));
            // Nothing waits: both events go to the outbox at once.
            let poll = press.poll(&mut Context::from_waker(Waker::noop()));
            assert!(matches!(poll, Poll::Ready(Ok(()))));
        });
        assert_eq!(info.count_total, 0, "press allocated {info:?}");
        // The device got the two events of this press, down then up. The
        // wait keeps the outbox from filling.
        device.log.wait(|l| l.buttons.len() >= 2 * presses).await;
        let log = device.log.lock().unwrap();
        assert_eq!(log.buttons.len(), 2 * presses);
        assert_eq!(log.buttons[2 * presses - 2..], events);
    }
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
}

/// A panic in a task of the fake device fails the test when its `Fake` is
/// dropped.
#[tokio::test]
#[should_panic(expected = "a task of the fake device panicked")]
async fn fake_task_panic_fails_the_test() {
    let log = Fake::default();
    let task = spawn_fake(&log, async { panic!("planned panic of the fake task") });
    let result = tokio::time::timeout(WAIT_LIMIT, task).await.unwrap();
    assert!(result.unwrap_err().is_panic());
    drop(log);
}

/// A command allocates the same with and without an active app: the player
/// path is appended from kept bytes, so it adds no allocation. The counter
/// is per thread, and it counts only while the command is polled.
#[tokio::test]
async fn command_allocations() {
    use std::future::poll_fn;
    use std::pin::pin;
    use std::task::Poll;

    use allocation_counter::measure;

    /// Most allocations of one command: its `commandID` and the channel
    /// for its answer.
    const MAX: u64 = 2;

    // Sends `Play` on a new connection, with an active app unless `idle`.
    // Returns the allocations of the call and the player path that the
    // device got.
    let play = async |idle: bool| {
        let device = start_device().await;
        device.log.lock().unwrap().idle = idle;
        let client = connect_to(&device).await;
        if !idle {
            wait_app(&client, "com.apple.TVMusic").await;
        }
        // The first commands size the outbox and the list of waiting
        // requests.
        for _ in 0..3 {
            client.command(Command::Play).await.unwrap();
        }
        let before = device.log.lock().unwrap().command_messages.clone();
        assert_eq!(before.len(), 3);

        let mut allocations = 0;
        {
            let mut command = pin!(client.command(Command::Play));
            let polled = poll_fn(|cx| {
                let mut poll = Poll::Pending;
                let info = measure(|| poll = command.as_mut().poll(cx));
                allocations += info.count_total;
                poll
            });
            tokio::time::timeout(WAIT_LIMIT, polled)
                .await
                .unwrap()
                .unwrap();
        }
        // The device got one more `Play`, with its own `commandID`.
        let mut after = device.log.lock().unwrap().command_messages.clone();
        assert_eq!(after.len(), 4);
        let sent = after.pop().unwrap();
        assert_eq!(sent.command, Some(Command::Play as i32));
        let command_id = |c: &proto::SendCommandMessage| {
            let options = c.options.as_ref().unwrap();
            options.command_id.clone().unwrap()
        };
        assert!(before.iter().all(|c| command_id(c) != command_id(&sent)));
        client.close().await.unwrap();
        device.log.assert_closes(3).await;
        (allocations, sent.player_path)
    };

    let (with_app, path) = play(false).await;
    assert_music_path(path.as_ref());
    let (without_app, path) = play(true).await;
    assert_eq!(path, None);
    assert!(
        with_app <= MAX && without_app <= MAX,
        "allocations: {with_app} with an app, {without_app} without"
    );
    assert_eq!(with_app, without_app);
}

/// Options with the AirPlay password `password`.
fn options_with_password(password: &str) -> ClientOptions {
    let mut options = options();
    options.airplay_password = Some(ratv::SecretString::from(password));
    options
}

/// Makes `log` a device that asks for the password `secret`.
fn require_password(log: &Fake) {
    let mut log = log.lock().unwrap();
    log.challenge = Some(CHALLENGE);
    log.password = Some("secret");
}

/// A fake device that asks for the password `secret`.
async fn start_password_device(fault: Fault) -> Device {
    let device = start_faulty_device(fault).await;
    require_password(&device.log);
    device
}

/// Fails unless `request` carries the answer to [`CHALLENGE`] with
/// `password` for its own method and URI.
#[track_caller]
fn assert_answer(request: &Request, password: &str) {
    let expected = authorization(password, &request.method, &request.uri);
    assert_eq!(request.authorization.as_deref(), Some(&expected[..]));
}

/// The methods of `requests`, in order.
fn methods(requests: &[Request]) -> Vec<&str> {
    requests.iter().map(|r| &r.method[..]).collect()
}

/// With the right password, the first SETUP is sent once more with the
/// answer, and every later request carries the answer for its own method
/// and URI.
#[tokio::test]
async fn airplay_password_accepted() {
    let device = start_password_device(Fault::None).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options_with_password("secret"))
        .await
        .unwrap();
    assert!(client.is_connected());
    // The first feedback request comes after 2 s.
    device.log.wait(|l| l.feedback >= 1).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    assert!(log.teardown);
    let requests = &log.requests;
    let [first, second, ..] = &requests[..] else {
        panic!("{requests:?}");
    };
    // The challenge for the first SETUP, which follows the two pair-verify
    // requests.
    assert_eq!((&first.method[..], first.cseq), ("SETUP", Some(2)));
    assert_eq!(first.authorization, None);
    assert!(first.refused);
    // The same SETUP as a new request.
    assert_eq!((&second.method[..], second.cseq), ("SETUP", Some(3)));
    assert_eq!(second.uri, first.uri);
    assert_eq!(second.body, first.body);
    assert!(!second.body.is_empty());
    for (request, cseq) in requests[1..].iter().zip(3..) {
        assert_answer(request, "secret");
        assert_eq!(request.cseq, Some(cseq));
        assert!(!request.refused, "{request:?}");
    }
    let methods = methods(requests);
    assert_eq!(methods[..4], ["SETUP", "SETUP", "RECORD", "SETUP"]);
    assert_eq!(methods.last(), Some(&"TEARDOWN"));
    assert!(methods[4..methods.len() - 1].iter().all(|m| *m == "POST"));
    assert_eq!(methods.len() - 5, log.feedback);
    // The feedback request has its own URI in the answer.
    assert_eq!(requests[4].uri, "/feedback");
    assert_ne!(requests[4].uri, first.uri);
}

/// A device that asks for no password gets no `Authorization` header, also
/// when a password is set.
#[tokio::test]
async fn airplay_password_not_sent_without_challenge() {
    let device = start_device().await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let client = Client::connect(addr, &credentials(), &options_with_password("secret"))
        .await
        .unwrap();
    // The first feedback request comes after 2 s.
    device.log.wait(|l| l.feedback >= 1).await;
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert!(log.requests.iter().any(|r| r.uri == "/feedback"));
    assert_eq!(
        methods(&log.requests)[..3],
        ["SETUP", "RECORD", "SETUP"],
        "{:?}",
        log.requests
    );
    assert_eq!(log.requests.last().unwrap().method, "TEARDOWN");
    for request in &log.requests {
        assert_eq!(request.authorization, None, "{request:?}");
        assert!(!request.refused, "{request:?}");
    }
}

/// Without a password, a challenge fails the connect. The SETUP is not sent
/// again, and TEARDOWN carries no answer.
#[tokio::test]
async fn airplay_password_required() {
    let device = start_password_device(Fault::None).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let err = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Airplay(ratv_airplay::Error::PasswordRequired)),
        "{err:?}"
    );
    assert!(err.is_password_required());
    assert!(!err.is_password_rejected());
    assert!(err.is_rejected());
    assert!(!err.is_auth());
    assert!(!err.is_transient());
    // Control. The events connection was not made.
    device.log.assert_closes(1).await;
    let log = device.log.lock().unwrap();
    assert!(log.teardown);
    assert_eq!(methods(&log.requests), ["SETUP", "TEARDOWN"]);
    assert!(log.requests[0].refused);
    assert!(log.requests.iter().all(|r| r.authorization.is_none()));
}

/// A wrong password fails the connect after one answer: no third SETUP.
#[tokio::test]
async fn airplay_password_wrong() {
    let device = start_password_device(Fault::None).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let err = Client::connect(addr, &credentials(), &options_with_password("wrong"))
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Airplay(ratv_airplay::Error::PasswordRejected)),
        "{err:?}"
    );
    assert!(err.is_password_rejected());
    assert!(!err.is_password_required());
    assert!(err.is_rejected());
    assert!(!err.is_auth());
    assert!(!err.is_transient());
    // Control. The events connection was not made.
    device.log.assert_closes(1).await;
    let log = device.log.lock().unwrap();
    assert_eq!(methods(&log.requests), ["SETUP", "SETUP", "TEARDOWN"]);
    assert_eq!(log.requests[0].authorization, None);
    // The answers are made with the wrong password, so the device refuses
    // TEARDOWN too.
    for request in &log.requests[1..] {
        assert_answer(request, "wrong");
        assert!(request.refused, "{request:?}");
    }
}

/// Status 401 for RECORD or for the data stream SETUP, after the answer was
/// accepted for the first SETUP, is a rejected password. Without an answer
/// it stays status 401.
#[tokio::test]
async fn airplay_password_refused_after_the_answer() {
    for (fault, refused) in [(Fault::Record401, "RECORD"), (Fault::DataSetup401, "SETUP")] {
        let device = start_password_device(fault).await;
        let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
        let err = Client::connect(addr, &credentials(), &options_with_password("secret"))
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Airplay(ratv_airplay::Error::PasswordRejected)),
            "{refused}: {err:?}"
        );
        // Control and events. The data connection was not made.
        device.log.assert_closes(2).await;
        {
            let log = device.log.lock().unwrap();
            assert!(log.teardown);
            let requests = &log.requests;
            assert_eq!(
                methods(requests),
                ["SETUP", "SETUP", "RECORD", "SETUP", "TEARDOWN"]
            );
            let at = if refused == "RECORD" { 2 } else { 3 };
            for (i, request) in requests.iter().enumerate().skip(1) {
                assert_answer(request, "secret");
                assert_eq!(request.refused, i == at, "{request:?}");
            }
        }

        // The same answers from a device that sent no challenge.
        let device = start_faulty_device(fault).await;
        let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
        let err = Client::connect(addr, &credentials(), &options_with_password("secret"))
            .await
            .unwrap_err();
        assert!(
            matches!(err, Error::Airplay(ratv_airplay::Error::Status(401))),
            "{refused}: {err:?}"
        );
        assert!(!err.is_password_rejected());
        assert!(!err.is_password_required());
        device.log.assert_closes(2).await;
        let log = device.log.lock().unwrap();
        assert!(log.teardown);
        assert!(log.requests.iter().all(|r| r.authorization.is_none()));
    }
}

/// Status 453 for a request with the answer is a locked password check: the
/// request is not sent again. Without an answer it stays status 453.
#[tokio::test]
async fn airplay_password_locked() {
    // The second SETUP gets status 453.
    let device = start_password_device(Fault::PasswordLocked).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let err = Client::connect(addr, &credentials(), &options_with_password("secret"))
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Airplay(ratv_airplay::Error::PasswordLocked)),
        "{err:?}"
    );
    assert!(err.is_password_locked());
    assert!(!err.is_password_rejected());
    assert!(!err.is_password_required());
    assert!(err.is_rejected());
    assert!(!err.is_auth());
    assert!(!err.is_transient());
    // Control. The events connection was not made.
    device.log.assert_closes(1).await;
    {
        let log = device.log.lock().unwrap();
        assert_eq!(methods(&log.requests), ["SETUP", "SETUP", "TEARDOWN"]);
        assert_eq!(log.requests[0].authorization, None);
        // TEARDOWN carries the answer, so the device refuses it too.
        for request in &log.requests[1..] {
            assert_answer(request, "secret");
            assert!(request.refused, "{request:?}");
        }
    }

    // RECORD gets status 453 after the answer was accepted for the SETUP.
    let device = start_password_device(Fault::Record453).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let err = Client::connect(addr, &credentials(), &options_with_password("secret"))
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Airplay(ratv_airplay::Error::PasswordLocked)),
        "{err:?}"
    );
    // Control and events. The data connection was not made.
    device.log.assert_closes(2).await;
    {
        let log = device.log.lock().unwrap();
        assert!(log.teardown);
        let requests = &log.requests;
        assert_eq!(
            methods(requests),
            ["SETUP", "SETUP", "RECORD", "SETUP", "TEARDOWN"]
        );
        for (i, request) in requests.iter().enumerate().skip(1) {
            assert_answer(request, "secret");
            assert_eq!(request.refused, i == 2, "{request:?}");
        }
    }

    // The same answer from a device that sent no challenge.
    let device = start_faulty_device(Fault::Record453).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let err = Client::connect(addr, &credentials(), &options_with_password("secret"))
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Airplay(ratv_airplay::Error::Status(453))),
        "{err:?}"
    );
    assert!(!err.is_password_locked());
    device.log.assert_closes(2).await;
    let log = device.log.lock().unwrap();
    assert!(log.teardown);
    assert!(log.requests.iter().all(|r| r.authorization.is_none()));
}

/// Status 500 for RECORD fails the connect with that status.
#[tokio::test]
async fn record_refused_with_status_500() {
    let device = start_faulty_device(Fault::Record500).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let err = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Airplay(ratv_airplay::Error::Status(500))),
        "{err:?}"
    );
    // Control and events. The data connection was not made.
    device.log.assert_closes(2).await;
    let log = device.log.lock().unwrap();
    assert!(log.teardown);
    assert_eq!(
        methods(&log.requests),
        ["SETUP", "RECORD", "SETUP", "TEARDOWN"]
    );
}

/// Connects to a device with `fault` in pair-verify. Returns the error, after
/// the checks that only pair-verify M1 came and that the client closed the
/// control connection gracefully.
async fn failed_verify(fault: Fault) -> Error {
    let device = start_faulty_device(fault).await;
    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
    let err = Client::connect(addr, &credentials(), &options())
        .await
        .unwrap_err();
    // The control connection.
    device.log.assert_closes(1).await;
    let log = device.log.lock().unwrap();
    // No pair-verify M3.
    assert_eq!(log.verify_requests, 1, "{err:?}");
    // No SETUP and no TEARDOWN.
    assert!(log.device_ids.is_empty(), "{:?}", log.device_ids);
    assert!(log.requests.is_empty(), "{:?}", log.requests);
    assert!(!log.teardown);
    err
}

/// An answer to pair-verify M1 with status 200 and no body is
/// `AccessDenied`. Pair-verify M3 and SETUP are not sent.
#[tokio::test]
async fn empty_pair_verify_answer_is_access_denied() {
    let err = failed_verify(Fault::VerifyEmpty).await;
    let Error::Airplay(inner @ ratv_airplay::Error::AccessDenied) = &err else {
        panic!("{err:?}");
    };
    assert_eq!(
        inner.to_string(),
        "the device allows access only to people who share its home"
    );
}

/// An answer to pair-verify M1 with status 200 and a body that has no state
/// item fails with the pairing error of that body.
#[tokio::test]
async fn pair_verify_answer_without_state_is_a_pairing_error() {
    let err = failed_verify(Fault::VerifyNoState).await;
    assert!(
        matches!(
            err,
            Error::Hap(ratv_hap::Error::UnexpectedState {
                expected: 2,
                got: None
            })
        ),
        "{err:?}"
    );
}

/// An answer to pair-verify M1 with status 403 and no body stays status 403.
#[tokio::test]
async fn pair_verify_refused_with_status_403() {
    let err = failed_verify(Fault::Verify403).await;
    assert!(
        matches!(err, Error::Airplay(ratv_airplay::Error::Status(403))),
        "{err:?}"
    );
}

/// A challenge that is not a Digest challenge without `qop` is not answered,
/// with or without a password set.
#[tokio::test]
async fn airplay_password_not_sent_for_other_challenges() {
    for challenge in [
        r#"Basic realm="airplay""#,
        r#"Digest realm="airplay", nonce="QUJDREVG", qop="auth""#,
    ] {
        for options in [options_with_password("secret"), options()] {
            let device = start_device().await;
            device.log.lock().unwrap().challenge = Some(challenge);
            let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
            let err = Client::connect(addr, &credentials(), &options)
                .await
                .unwrap_err();
            assert!(
                matches!(err, Error::Airplay(ratv_airplay::Error::Status(401))),
                "{challenge}: {err:?}"
            );
            assert!(!err.is_password_required());
            assert!(!err.is_password_rejected());
            // Control. The events connection was not made.
            device.log.assert_closes(1).await;
            let log = device.log.lock().unwrap();
            assert!(log.teardown);
            assert_eq!(methods(&log.requests), ["SETUP", "TEARDOWN"]);
            assert!(log.requests.iter().all(|r| r.authorization.is_none()));
        }
    }
}

/// A connect that starts again after a stall answers the challenge of the
/// new connection.
#[tokio::test]
async fn airplay_password_after_stalled_record() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (first, second) = (Fake::default(), Fake::default());
    require_password(&first);
    require_password(&second);
    let devices = vec![
        (first.clone(), Fault::Record),
        (second.clone(), Fault::None),
    ];
    spawn_fake(&first, serve(listener, devices));
    let mut options = options_with_password("secret");
    options.stall_timeout = Some(Duration::from_millis(200));
    let client = Client::connect(addr, &credentials(), &options)
        .await
        .unwrap();
    // Control and events. The data connection was not made.
    assert_dropped(&first, 2).await;
    for log in [&first, &second] {
        let log = log.lock().unwrap();
        let requests = &log.requests;
        assert_eq!(
            methods(requests)[..4],
            ["SETUP", "SETUP", "RECORD", "SETUP"]
        );
        assert_eq!(requests[0].authorization, None);
        assert!(requests[0].refused);
        for request in &requests[1..] {
            assert_answer(request, "secret");
            assert!(!request.refused, "{request:?}");
        }
    }
    drop(client);
    second.assert_closes(3).await;
}

/// `count` song ids: 1000, 1001 and so on.
fn song_ids(count: usize) -> Vec<u64> {
    (1000..).take(count).collect()
}

/// Calls `play_apple_music_songs` with `count` songs, no album and the
/// start index `start`.
async fn play_songs(client: &Client, count: usize, start: usize) -> Result<(), Error> {
    let ids = song_ids(count);
    let mut songs = mrp::AppleMusicSongs::new(&ids);
    songs.start = start;
    client.play_apple_music_songs(&songs).await
}

/// The send error and the handler status of a failed command.
#[track_caller]
fn command_failed(result: Result<(), Error>) -> (i32, i32) {
    match result {
        Err(Error::CommandFailed {
            send_error,
            handler_status,
        }) => (send_error, handler_status),
        other => panic!("{other:?}"),
    }
}

/// Fails unless `msg` is `command` for the Music app: a player path with
/// only the client `com.apple.TVMusic`, `sendOptions` with this value and a
/// `commandID`. Returns the `commandID`.
#[track_caller]
fn assert_music_command(
    msg: &proto::SendCommandMessage,
    command: Command,
    send_options: u32,
) -> String {
    assert_eq!(msg.command, Some(command as i32));
    let path = proto::PlayerPath {
        client: Some(proto::NowPlayingClient {
            bundle_identifier: Some("com.apple.TVMusic".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(msg.player_path, Some(path));
    let options = msg.options.as_ref().unwrap();
    assert_eq!(options.send_options, Some(send_options));
    let id = options.command_id.clone().unwrap();
    assert!(is_upper_uuid(&id), "{id}");
    id
}

/// The commands that the device got from the command with the index `from`
/// on, each with its queue offset.
fn steps(log: &Log, from: usize) -> Vec<(Command, Option<i32>)> {
    let step = |msg: &proto::SendCommandMessage| {
        let command = Command::try_from(msg.command.unwrap()).unwrap();
        let options = msg.options.as_ref();
        (command, options.and_then(|o| o.playback_queue_offset))
    };
    log.command_messages[from..].iter().map(step).collect()
}

/// The steps of a call with these queue offsets of its moves. `play` adds
/// the `Play` after the moves.
fn expected_steps(offsets: &[i32], play: bool) -> Vec<(Command, Option<i32>)> {
    let mut steps = vec![
        (Command::PrepareForSetQueue, None),
        (Command::SetPlaybackQueue, None),
    ];
    let moves = offsets
        .iter()
        .map(|&o| (Command::PlayItemInPlaybackQueue, Some(o)));
    steps.extend(moves);
    if play {
        steps.push((Command::Play, None));
    }
    steps
}

/// Fails unless the command with the index `later` came at least 300 ms
/// after the one before it.
#[track_caller]
fn assert_waited(log: &Log, later: usize) {
    let gap = log.command_times[later] - log.command_times[later - 1];
    assert!(gap >= Duration::from_millis(300), "{gap:?}");
}

/// `AppleMusicSongs::new` has no album and starts at the first song.
#[test]
fn apple_music_songs_new() {
    let songs = mrp::AppleMusicSongs::new(&[11, 12, 13]);
    assert_eq!(songs.songs, [11, 12, 13]);
    assert_eq!(songs.album, None);
    assert_eq!(songs.start, 0);
}

/// With `start` 0 the call sends the two queue commands, each with a new
/// `commandID`, `sendOptions` 1 and the Music player path. The queue data
/// starts playback and names the album and the songs in order.
#[tokio::test]
async fn music_songs_from_first_song() {
    fn assert_send<T: Send>(_: &T) {}

    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    let ids = song_ids(12);
    let mut songs = mrp::AppleMusicSongs::new(&ids);
    songs.album = Some(10);
    // A host can run the call in a task of its own.
    let call = client.play_apple_music_songs(&songs);
    assert_send(&call);
    call.await.unwrap();
    // No album, and songs in another order.
    let other = mrp::AppleMusicSongs::new(&[12, 11]);
    client.play_apple_music_songs(&other).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let [prepare, queue, _, second_queue] = &log.command_messages[..] else {
        panic!("{:?}", log.command_messages);
    };
    assert_eq!(
        steps(&log, 0),
        [expected_steps(&[], false), expected_steps(&[], false)].concat()
    );
    let prepare_id = assert_music_command(prepare, Command::PrepareForSetQueue, 1);
    let queue_id = assert_music_command(queue, Command::SetPlaybackQueue, 1);
    assert_ne!(prepare_id, queue_id);
    // No other option.
    let expected = proto::CommandOptions {
        command_id: Some(prepare_id),
        send_options: Some(1),
        ..Default::default()
    };
    assert_eq!(prepare.options, Some(expected));
    let expected = proto::CommandOptions {
        command_id: Some(queue_id),
        send_options: Some(1),
        system_app_playback_queue_data: queue
            .options
            .as_ref()
            .unwrap()
            .system_app_playback_queue_data
            .clone(),
        ..Default::default()
    };
    assert_eq!(queue.options, Some(expected));
    let expected = MusicQueue {
        play: true,
        album: Some(10),
        songs: ids,
    };
    assert_eq!(music_queue(queue), expected);
    let expected = MusicQueue {
        play: true,
        album: None,
        songs: vec![12, 11],
    };
    assert_eq!(music_queue(second_queue), expected);
}

/// Each command of the call names only the Music app, also when another
/// app is the active one. The two commands after the queue carry
/// `sendOptions` 0.
#[tokio::test]
async fn music_songs_name_the_music_app() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    push(&client, &device.log, second_app()).await;
    wait_app(&client, "com.example.Video").await;
    play_songs(&client, 3, 0).await.unwrap();
    play_songs(&client, 3, 2).await.unwrap();
    // Another command names the active app.
    client.command(Command::Pause).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let mut expected = expected_steps(&[], false);
    expected.extend(expected_steps(&[2], true));
    expected.push((Command::Pause, None));
    assert_eq!(steps(&log, 0), expected);
    let send_options = [1, 1, 1, 1, 0, 0];
    let mut ids = std::collections::HashSet::new();
    for (msg, send_options) in log.command_messages.iter().zip(send_options) {
        let command = Command::try_from(msg.command.unwrap()).unwrap();
        assert!(ids.insert(assert_music_command(msg, command, send_options)));
    }
    let pause = log.command_messages.last().unwrap();
    let path = pause.player_path.as_ref().unwrap();
    assert_eq!(path.client, Some(video_client()));
}

/// With a start index the call sends the full list with `PQip` false, then
/// moves of at most 50 songs that add up to the index, then `Play`. Each
/// command has its own `commandID`. A later move comes 300 ms after the
/// answer of the move before it.
#[tokio::test]
async fn music_songs_start_index() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    wait_app(&client, "com.apple.TVMusic").await;
    play_songs(&client, 12, 5).await.unwrap();
    play_songs(&client, 100, 60).await.unwrap();
    play_songs(&client, 200, 100).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let expected = [
        expected_steps(&[5], true),
        expected_steps(&[50, 10], true),
        expected_steps(&[50, 50], true),
    ];
    assert_eq!(steps(&log, 0), expected.concat());
    let [prepare, queue, moved, play] = &log.command_messages[..4] else {
        panic!("{:?}", log.command_messages);
    };
    let ids = [
        assert_music_command(prepare, Command::PrepareForSetQueue, 1),
        assert_music_command(queue, Command::SetPlaybackQueue, 1),
        assert_music_command(moved, Command::PlayItemInPlaybackQueue, 0),
        assert_music_command(play, Command::Play, 0),
    ];
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), 4);
    // The move has only its offset, the `Play` no option of its own.
    let expected = proto::CommandOptions {
        command_id: Some(ids[2].clone()),
        send_options: Some(0),
        playback_queue_offset: Some(5),
        ..Default::default()
    };
    assert_eq!(moved.options, Some(expected));
    let expected = proto::CommandOptions {
        command_id: Some(ids[3].clone()),
        send_options: Some(0),
        ..Default::default()
    };
    assert_eq!(play.options, Some(expected));
    for (index, count) in [(1, 12), (5, 100), (10, 200)] {
        let expected = MusicQueue {
            play: false,
            album: None,
            songs: song_ids(count),
        };
        assert_eq!(music_queue(&log.command_messages[index]), expected);
    }
    // The second move of the two later calls.
    assert_waited(&log, 7);
    assert_waited(&log, 12);
}

/// The largest list from its last song: 9 moves of 50 songs and one of 49.
#[tokio::test]
async fn music_songs_largest_list_from_last_song() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    play_songs(&client, mrp::MAX_QUEUE_SONGS, 499)
        .await
        .unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;

    let log = device.log.lock().unwrap();
    let mut offsets = [50; 10];
    offsets[9] = 49;
    assert_eq!(steps(&log, 0), expected_steps(&offsets, true));
    let expected = MusicQueue {
        play: false,
        album: None,
        songs: song_ids(500),
    };
    assert_eq!(music_queue(&log.command_messages[1]), expected);
    for later in 3..12 {
        assert_waited(&log, later);
    }
}

/// A song list that is empty or too long and a start index after the last
/// song fail before anything is sent. The song list is checked first.
#[tokio::test]
async fn music_songs_arguments_checked() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let cases = [
        (0, 0, Argument::Songs),
        (501, 0, Argument::Songs),
        (3, 3, Argument::StartIndex),
        (501, 600, Argument::Songs),
    ];
    for (count, start, argument) in cases {
        let err = play_songs(&client, count, start).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidArgument(a) if a == argument),
            "{err}"
        );
    }
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(device.log.lock().unwrap().commands, []);
}

/// A step that fails ends the call with its error, and the later steps are
/// not sent. A nested send error counts for the commands of the call, and
/// not for another playback call.
#[tokio::test]
async fn music_songs_failed_step_ends_the_call() {
    use CommandError::{Handler, Nested, Send};

    let device = start_device().await;
    let client = connect_to(&device).await;
    let queue = Command::SetPlaybackQueue;
    let moved = Command::PlayItemInPlaybackQueue;
    // The command that fails, its error, the error of the call, and the
    // steps that the device gets.
    let cases = [
        (
            Command::PrepareForSetQueue,
            Send(1),
            (1, 0),
            vec![(Command::PrepareForSetQueue, None)],
        ),
        (queue, Handler(2), (0, 2), expected_steps(&[], false)),
        (moved, Handler(404), (0, 404), expected_steps(&[2], false)),
        (Command::Play, Send(1), (1, 0), expected_steps(&[2], true)),
        (queue, Nested(10), (10, 0), expected_steps(&[], false)),
        (
            Command::PrepareForSetQueue,
            Nested(10),
            (10, 0),
            vec![(Command::PrepareForSetQueue, None)],
        ),
        // Only a move is sent again.
        (Command::Play, Nested(7), (7, 0), expected_steps(&[2], true)),
    ];
    for (command, error, failed, expected) in cases {
        let from = {
            let mut log = device.log.lock().unwrap();
            log.command_faults = vec![CommandFault::new(command, error, 1)];
            log.commands.len()
        };
        let result = play_songs(&client, 3, 2).await;
        assert_eq!(command_failed(result), failed, "{command:?}");
        assert_eq!(steps(&device.log.lock().unwrap(), from), expected);
    }
    // The same call works when no step fails.
    play_songs(&client, 3, 2).await.unwrap();

    // Another playback call does not read the nested send error.
    let fault = CommandFault::new(Command::Pause, Nested(7), 1);
    device.log.lock().unwrap().command_faults = vec![fault];
    client.command(Command::Pause).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert_eq!(log.command_faults[0].answers, 0);
}

/// A move with the nested send error 7 is sent again with a new
/// `commandID`, 300 ms after the refused answer. A move with another
/// nested send error is not sent again.
#[tokio::test]
async fn music_songs_refused_move_is_sent_again() {
    use CommandError::Nested;

    let device = start_device().await;
    let client = connect_to(&device).await;
    let moved = Command::PlayItemInPlaybackQueue;
    device.log.lock().unwrap().command_faults = vec![CommandFault::new(moved, Nested(7), 1)];
    play_songs(&client, 4, 3).await.unwrap();
    {
        let log = device.log.lock().unwrap();
        assert_eq!(steps(&log, 0), expected_steps(&[3, 3], true));
        let first = assert_music_command(&log.command_messages[2], moved, 0);
        let second = assert_music_command(&log.command_messages[3], moved, 0);
        assert_ne!(first, second);
        assert_waited(&log, 3);
    }

    device.log.lock().unwrap().command_faults = vec![CommandFault::new(moved, Nested(10), 1)];
    let result = play_songs(&client, 4, 3).await;
    assert_eq!(command_failed(result), (10, 0));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert_eq!(steps(&log, 5), expected_steps(&[3], false));
}

/// A move that the device always refuses is sent 11 times. Then the call
/// fails with the send error 7 and sends no `Play`.
#[tokio::test]
async fn music_songs_move_always_refused() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let moved = Command::PlayItemInPlaybackQueue;
    let fault = CommandFault::new(moved, CommandError::Nested(7), usize::MAX);
    device.log.lock().unwrap().command_faults = vec![fault];
    let result = play_songs(&client, 4, 3).await;
    assert_eq!(command_failed(result), (7, 0));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    assert_eq!(steps(&log, 0), expected_steps(&[3; 11], false));
    for later in 3..13 {
        assert_waited(&log, later);
    }
}

/// The moves of one call share the limit of 10 more tries: the first move
/// is refused 6 times and the second 5 times.
#[tokio::test]
async fn music_songs_refused_moves_share_the_limit() {
    let device = start_device().await;
    let client = connect_to(&device).await;
    let moved = Command::PlayItemInPlaybackQueue;
    let refused = CommandError::Nested(7);
    let second = CommandFault {
        skip: 1,
        ..CommandFault::new(moved, refused, usize::MAX)
    };
    device.log.lock().unwrap().command_faults = vec![CommandFault::new(moved, refused, 6), second];
    let result = play_songs(&client, 100, 60).await;
    assert_eq!(command_failed(result), (7, 0));
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    let log = device.log.lock().unwrap();
    let mut offsets = [50; 12];
    offsets[7..].fill(10);
    assert_eq!(steps(&log, 0), expected_steps(&offsets, false));
}
