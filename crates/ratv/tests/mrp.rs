//! End-to-end tests against a fake AirPlay device on localhost.

// Fake devices may panic and write without a time limit.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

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
    // The fake device lists only scan rates.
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
    assert_eq!(device.log.lock().unwrap().voice.len(), 50);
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
    tv.set_playback_rate(8.0).await.unwrap(); // Listed scan rate.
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
    // Waits for the reply.
    tokio::time::timeout(WAIT_LIMIT, async {
        while messages
            .recv()
            .await
            .unwrap()
            .identifier()
            .is_none_or(|id| id != "item")
        {}
    })
    .await
    .unwrap();
    // A new request for the item would be sent while the task handles the
    // reply, so the device reads it before this command.
    client.command(Command::Play).await.unwrap();
    client.close().await.unwrap();
    device.log.assert_closes(3).await;
    assert_eq!(device.log.lock().unwrap().item_requests, 1);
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
        player_path: player_path("com.apple.TVMusic"),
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
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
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
    tokio::spawn({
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
    tokio::spawn(serve(listener, devices));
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
    tokio::spawn(serve(listener, devices));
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

    let refused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let companion = refused.local_addr().unwrap();
    drop(refused);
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

    let refused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let companion = refused.local_addr().unwrap();
    drop(refused);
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
    let refused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let companion = refused.local_addr().unwrap();
    drop(refused);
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

    let refused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = refused.local_addr().unwrap();
    drop(refused);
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
    tokio::spawn(pair_device(listener));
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
