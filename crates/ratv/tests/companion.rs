//! End-to-end tests against a fake Apple TV over an in-memory stream.

#![allow(
    clippy::unwrap_used,
    clippy::disallowed_methods,
    reason = "fake devices may panic and write without a time limit"
)]

include!("support/companion_device.rs");

use ratv::Argument;
use ratv::companion::{SwipeDirection, TouchPhase};

#[tokio::test]
async fn pairing_creates_credentials() {
    let (creds, controller) = pair().await;
    assert_eq!(creds.accessory_id(), DEVICE_ID);
    assert_eq!(creds.client_id(), controller.id);
    let meta = ratv_codec::opack::decode(controller.metadata.as_deref().unwrap()).unwrap();
    assert_eq!(meta.get("name").and_then(Value::as_str), Some("ratv"));
    // Credentials are the same after conversion to text and back.
    assert_eq!(
        creds
            .to_secret_string()
            .expose_secret()
            .parse::<Credentials>()
            .unwrap(),
        creds
    );
}

#[tokio::test]
async fn pairing_skips_other_frames() {
    let (client, device) = tokio::io::duplex(8192);
    let device = tokio::spawn(device_pair_setup_with_noise(device, true));
    let prompt = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap();
    let creds = prompt.finish(PIN).await.unwrap();
    let controller = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(creds.client_id(), controller.id);
}

#[tokio::test]
async fn invalid_pairing_reply_shows_frame() {
    let (client, mut device) = tokio::io::duplex(8192);
    let log = Fake::default();
    spawn_fake(&log, async move {
        let mut conn = Connection::new();
        read_frame(&mut device, &mut conn).await.unwrap();
        send(&mut device, &mut conn, FrameType::PAIR_SETUP_NEXT, &[]).await;
        read_frame(&mut device, &mut conn).await;
    });
    let err = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "pair-setup M2: invalid pairing reply (unexpected end of input): frame type 4, 0 bytes, starts with "
    );
}

/// A device that allows access only to people who share its home answers
/// pair-setup M1 with an error code and a message, and no pairing data.
#[tokio::test]
async fn pairing_refused_for_non_home_access() {
    // The reply of an Apple TV 4K with tvOS 27.3.1.
    const REPLY: &[u8] = b"\xE2\x43_ec\x31\x88\xE5\x43_em\x5BNon-home access not allowed";
    let (client, mut device) = tokio::io::duplex(8192);
    let device = tokio::spawn(async move {
        let mut conn = Connection::new();
        read_frame(&mut device, &mut conn).await.unwrap();
        send(&mut device, &mut conn, FrameType::PAIR_SETUP_NEXT, REPLY).await;
        // The client sends no pair-setup M3.
        assert!(read_frame(&mut device, &mut conn).await.is_none());
    });
    let err = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "pair-setup M2: device error 58760: \"Non-home access not allowed\""
    );
    assert!(
        matches!(
            err.root_cause(),
            Error::Companion(ratv_companion::Error::Device { code: 58_760, domain, message })
                if domain.is_empty() && message == "Non-home access not allowed"
        ),
        "{err:?}"
    );
    assert!(err.is_access_denied());
    assert!(!err.is_rejected());
    assert!(!err.is_auth());
    assert!(!err.is_transient());
    tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn pairing_close_shows_skipped_frames() {
    let (client, mut device) = tokio::io::duplex(8192);
    let log = Fake::default();
    spawn_fake(&log, async move {
        let mut conn = Connection::new();
        read_frame(&mut device, &mut conn).await.unwrap();
        send(&mut device, &mut conn, FrameType::NO_OP, &[]).await;
        send(&mut device, &mut conn, FrameType::U_OPACK, &[0xE0]).await;
    });
    let err = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "pair-setup M2: connection closed (skipped frames: type 1, 0 bytes; type 7, 1 bytes)"
    );
}

#[tokio::test(start_paused = true)]
async fn pairing_timeout_names_step() {
    let (client, mut device) = tokio::io::duplex(8192);
    let log = Fake::default();
    spawn_fake(&log, async move {
        let mut conn = Connection::new();
        read_frame(&mut device, &mut conn).await.unwrap();
        read_frame(&mut device, &mut conn).await;
    });
    let options = PairOptions::default();
    let pair = companion::pair_stream(client, &options);
    let err = tokio::time::timeout(WAIT_LIMIT, pair)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(err.to_string(), "pair-setup M2: timed out");
}

/// A pairing message that is too long for one frame is not sent.
#[tokio::test]
async fn pairing_with_too_long_name_fails() {
    let (client, device) = tokio::io::duplex(8192);
    let log = Fake::default();
    spawn_fake(&log, device_pair_setup_count(device));
    let mut options = PairOptions::default();
    options.name = "a".repeat(ratv_companion::MAX_MESSAGE_LEN + 1);
    let prompt = companion::pair_stream(client, &options).await.unwrap();
    let err = tokio::time::timeout(WAIT_LIMIT, prompt.finish(PIN))
        .await
        .unwrap()
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::Companion(ratv_companion::Error::FrameTooLarge(len))
                if len > ratv_companion::MAX_MESSAGE_LEN
        ),
        "{err}"
    );
}

/// A PIN that is empty or has a character that is not a digit is refused
/// before pair-setup step M3 is sent.
#[tokio::test]
async fn pairing_with_invalid_pin_fails() {
    for pin in ["", "12a4", " 1234", "1234\n", "١٢٣٤"] {
        let (client, device) = tokio::io::duplex(8192);
        let device = tokio::spawn(device_pair_setup_count(device));
        let prompt = companion::pair_stream(client, &PairOptions::default())
            .await
            .unwrap();
        let err = prompt.finish(pin).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidArgument(Argument::Pin)),
            "{pin:?}: {err}"
        );
        let (controller, frames) = tokio::time::timeout(WAIT_LIMIT, device)
            .await
            .unwrap()
            .unwrap();
        assert!(controller.is_none());
        // Only M1.
        assert_eq!(frames, 1, "{pin:?}");
    }
}

#[tokio::test]
async fn pairing_with_wrong_pin_fails() {
    let (client, device) = tokio::io::duplex(8192);
    let log = Fake::default();
    spawn_fake(&log, device_pair_setup_count(device));
    let prompt = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap();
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

/// A device that shows no PIN pairs with its AirPlay password as the
/// secret. A password of digits only is used as it is.
#[tokio::test]
async fn pairing_with_password() {
    for password in ["hunter2-airplay", "12345678"] {
        let (client, device) = tokio::io::duplex(8192);
        let device = tokio::spawn(device_pair_setup_with_password(device, password));
        let creds = companion::pair_stream(client, &PairOptions::default())
            .await
            .unwrap()
            .finish_with_password(&ratv::SecretString::from(password))
            .await
            .unwrap();
        let (controller, frames) = tokio::time::timeout(WAIT_LIMIT, device)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(creds.accessory_id(), DEVICE_ID, "{password}");
        assert_eq!(creds.client_id(), controller.unwrap().id, "{password}");
        // M1, M3 and M5.
        assert_eq!(frames, 3, "{password}");
    }
}

#[tokio::test]
async fn pairing_with_wrong_password_fails() {
    let (client, device) = tokio::io::duplex(8192);
    let log = Fake::default();
    spawn_fake(
        &log,
        device_pair_setup_with_password(device, "hunter2-airplay"),
    );
    let prompt = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap();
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
async fn pairing_with_empty_password_fails() {
    let (client, device) = tokio::io::duplex(8192);
    let device = tokio::spawn(device_pair_setup_with_password(device, "hunter2-airplay"));
    let prompt = companion::pair_stream(client, &PairOptions::default())
        .await
        .unwrap();
    let err = prompt
        .finish_with_password(&ratv::SecretString::from(""))
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::Password)),
        "{err}"
    );
    let (controller, frames) = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    assert!(controller.is_none());
    // Only M1.
    assert_eq!(frames, 1);
}

#[tokio::test]
async fn session_commands() {
    use companion::MediaControl::{Play, SetVolume, SkipBy};

    let (creds, controller) = pair().await;
    let log = Fake::default();
    // The test sends its own `_mcc` on a connection in the status form.
    log.lock().unwrap().no_media_command_checks = true;
    let (client_io, device_io) = tokio::io::duplex(8192);
    let device = spawn_fake(&log, device_session(device_io, controller, log.clone()));

    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    assert!(client.is_connected());
    assert_eq!(client.session_id() >> 32, 77);

    client.press(HidCommand::Select).await.unwrap();
    client.press(HidCommand::Screensaver).await.unwrap();
    client
        .hold(HidCommand::Home, Duration::from_millis(1))
        .await
        .unwrap();
    client.turn_on().await.unwrap();
    client.turn_off().await.unwrap();
    assert!((client.volume().await.unwrap() - 0.25).abs() < f32::EPSILON);
    // An own message, sent and read with the types that `ratv` exports.
    let reply = client.request(&own_message::GetVolume).await.unwrap();
    assert_eq!(own_message::volume(&reply), Some(0.25));
    client.set_volume(1.5).await.unwrap();
    // Limited like `set_volume`, and -0.0 becomes 0.0.
    for (sent, expected) in [(-0.0, 0.0), (2.0, 1.0)] {
        client.media(SetVolume(sent)).await.unwrap();
        settle(&client).await;
        let volume = log.lock().unwrap().volume.unwrap();
        assert_eq!(volume, expected);
        assert!(volume.is_sign_positive());
    }
    client.media(Play).await.unwrap();
    for (command, argument) in [
        (SkipBy(f64::NAN), Argument::Seconds),
        (SetVolume(f64::NAN), Argument::Volume),
    ] {
        let err = client.media(command).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidArgument(a) if a == argument),
            "{err}"
        );
    }
    assert_eq!(client.power_state().await.unwrap(), AttentionState::Awake);
    let accounts = client.accounts().await.unwrap();
    assert_eq!(accounts[1].name, "Ben");
    client.switch_account(&accounts[1].id).await.unwrap();
    let apps = client.apps().await.unwrap();
    assert_eq!(apps[0].name, "Netflix");
    client.launch_app("com.netflix.Netflix").await.unwrap();
    client.open_url("https://example.com").await.unwrap();

    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    client.append_text("lo").await.unwrap();
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hello"));
    client.set_text("abc").await.unwrap();
    assert_eq!(client.text().await.unwrap().as_deref(), Some("abc"));
    client.delete_text(1).await.unwrap();
    assert_eq!(client.text().await.unwrap().as_deref(), Some("ab"));
    client.clear_text().await.unwrap();
    assert_eq!(client.text().await.unwrap().as_deref(), Some(""));
    settle(&client).await;
    assert_eq!(log.lock().unwrap().text_field.before, "");

    client
        .swipe((0.8, 0.5), (0.2, 0.5), Duration::from_millis(48))
        .await
        .unwrap();
    client.tap().await.unwrap();

    client.close().await.unwrap();
    // `close` returns after the device closed, so the device has read all
    // that was sent.
    assert!(log.lock().unwrap().client_closed);
    tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    assert_eq!(&log.hid[..4], &[(6, 1), (6, 2), (11, 1), (11, 2)]);
    assert_eq!(log.hid.len(), 12);
    // The tap is Select down and up.
    assert_eq!(&log.hid[10..], &[(6, 1), (6, 2)]);
    assert_eq!(log.volume, Some(1.0));
    assert_eq!(
        log.launches,
        [
            ("LaunchApp", "com.netflix.Netflix".to_owned()),
            ("_launchApp", "https://example.com".to_owned()),
        ]
    );
    assert_eq!(log.account.as_deref(), Some("acc-2"));
    // Press, three moves ending at the target, release there, on a 1000 x 1000
    // touch area. The tap sends no touch event.
    assert_eq!(
        log.touches,
        [
            (800, 500, 1),
            (600, 500, 2),
            (400, 500, 2),
            (200, 500, 2),
            (200, 500, 4)
        ]
    );
    assert!(
        !log.session_stopped,
        "device ended the session after launch"
    );
}

use own_message::Silent;

/// In its own module with no imports, so it uses only `ratv` paths, as a
/// user of the library does.
mod own_message {
    /// Message that the fake device never answers.
    pub(super) struct Silent;

    impl ratv::companion::Outgoing for Silent {
        const ID: &str = "silent";
        fn content(&self, e: &mut ratv::companion::opack::Encoder<'_>) {
            e.dict(0, |_| {});
        }
    }

    /// Asks for the volume.
    pub(super) struct GetVolume;

    impl ratv::companion::Outgoing for GetVolume {
        const ID: &str = "_mcc";
        const TYPE: ratv::companion::MessageType = ratv::companion::MessageType::Request;
        fn content(&self, e: &mut ratv::companion::opack::Encoder<'_>) {
            e.dict(1, |e| {
                e.str("_mcc").int(5);
            });
        }
    }

    /// `_interest` event with the one name `name` under `key`.
    pub(super) struct Interest {
        pub(super) key: &'static str,
        pub(super) name: &'static str,
    }

    impl ratv::companion::Outgoing for Interest {
        const ID: &str = "_interest";
        const TYPE: ratv::companion::MessageType = ratv::companion::MessageType::Event;
        fn content(&self, e: &mut ratv::companion::opack::Encoder<'_>) {
            e.dict(1, |e| {
                e.str(self.key).array(1, |e| {
                    e.str(self.name);
                });
            });
        }
    }

    /// The volume in the answer to [`GetVolume`].
    pub(super) fn volume(reply: &[u8]) -> Option<f64> {
        let msg = ratv::companion::Message::decode(reply).unwrap();
        let value: &ratv::companion::opack::Value<'_> = msg.field("_vol")?;
        value.as_f64()
    }
}

/// The fake device never answers `silent`, so the request times out.
/// After two such timeouts with nothing received, the connection closes.
#[tokio::test]
async fn request_timeout() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut opts = ClientOptions::default();
    opts.timeout = Duration::from_millis(100);
    opts.connect_timeout = Some(WAIT_LIMIT);
    let client = companion::Client::connect_stream(client_io, &creds, &opts)
        .await
        .unwrap();
    let err = client.request(&Silent).await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("silent")), "{err}");
    assert!(client.is_connected());
    let _ = client.request(&Silent).await;
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    log.assert_closes(1).await;
}

#[tokio::test]
async fn disconnect_fails_pending_requests() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    let device = spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    device.abort();
    let _ = device.await;
    let err = client.press(HidCommand::Up).await.unwrap_err();
    // `Closed` if the client saw the end before the press.
    assert!(matches!(err, Error::Disconnected | Error::Closed), "{err}");
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(reason.is_some());
    assert!(!client.is_connected());
    let err = client.refresh().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.no_close_check("the fake device is stopped, so it sees no close");
}

#[tokio::test]
async fn clones_share_session() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    let clone = client.clone();
    tokio::spawn(async move { clone.press(HidCommand::Up).await })
        .await
        .unwrap()
        .unwrap();
    client.close().await.unwrap();
    // Closed with `close`, so there is no error.
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(reason.is_none(), "{reason:?}");
    assert!(!client.is_connected());
    let err = client.press(HidCommand::Up).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Stream whose writes wait while it is blocked, or fail.
struct Gate {
    io: DuplexStream,
    blocked: Blocked,
    /// Number of writes after which the stream blocks by itself.
    writes_left: Option<usize>,
    /// Error of each write after `writes_left` writes. The stream then does
    /// not block.
    fail: Option<fn() -> std::io::Error>,
}

impl tokio::io::AsyncRead for Gate {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl tokio::io::AsyncWrite for Gate {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        {
            let mut blocked = self.blocked.lock().unwrap();
            if blocked.2 {
                return std::task::Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
            }
            if blocked.0 {
                blocked.1 = Some(cx.waker().clone());
                return std::task::Poll::Pending;
            }
        }
        if self.writes_left == Some(0)
            && let Some(fail) = self.fail
        {
            return std::task::Poll::Ready(Err(fail()));
        }
        let result = std::pin::Pin::new(&mut self.io).poll_write(cx, buf);
        if result.is_ready()
            && let Some(left) = &mut self.writes_left
        {
            *left = left.saturating_sub(1);
            if *left == 0 && self.fail.is_none() {
                self.blocked.lock().unwrap().0 = true;
            }
        }
        result
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// Writes wait, waker of the waiting write, writes fail.
type Blocked = Arc<Watched<(bool, Option<std::task::Waker>, bool)>>;

/// Connects through a [`Gate`] with a timeout of 100 ms. Silent timeouts
/// never close the connection.
async fn connect_gated() -> (companion::Client, Fake, Blocked) {
    // With the default of 2, two silent timeouts would close the connection.
    connect_gated_with(0).await
}

/// Connects through a [`Gate`] with a timeout of 100 ms.
async fn connect_gated_with(max_silent_timeouts: u32) -> (companion::Client, Fake, Blocked) {
    let mut opts = options();
    opts.max_silent_timeouts = max_silent_timeouts;
    connect_gated_options(Fake::default(), opts).await
}

/// Connects through a [`Gate`] to the fake device `log`, with `opts` and a
/// timeout of 100 ms.
async fn connect_gated_options(
    log: Fake,
    mut opts: ClientOptions,
) -> (companion::Client, Fake, Blocked) {
    let (creds, controller) = pair().await;
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let blocked = Blocked::default();
    let gate = Gate {
        io: client_io,
        blocked: blocked.clone(),
        writes_left: None,
        fail: None,
    };
    opts.timeout = Duration::from_millis(100);
    opts.connect_timeout = Some(WAIT_LIMIT);
    let client = companion::Client::connect_stream(gate, &creds, &opts)
        .await
        .unwrap();
    (client, log, blocked)
}

/// Blocks writes and waits until the background task waits in a write.
/// Messages queued after this stay in the outbox.
async fn block_writes(client: &companion::Client, blocked: &Blocked) {
    blocked.lock().unwrap().0 = true;
    client.send_event(&Silent).await.unwrap();
    blocked.wait(|b| b.1.is_some()).await;
}

/// Makes the waiting write and all later writes fail.
fn fail_writes(blocked: &Blocked) {
    let waker = {
        let mut blocked = blocked.lock().unwrap();
        blocked.2 = true;
        blocked.1.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

fn unblock_writes(blocked: &Blocked) {
    let waker = {
        let mut blocked = blocked.lock().unwrap();
        blocked.0 = false;
        blocked.1.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

#[tokio::test]
async fn request_not_written_is_not_sent() {
    let (client, log, blocked) = connect_gated().await;
    blocked.lock().unwrap().0 = true;
    // The background task takes it and then waits in the write.
    let err = client
        .button(HidCommand::Select, ButtonState::Down)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_hidC")), "{err}");
    assert!(!err.is_not_sent());
    // Stays in the outbox, so it is removed.
    let err = client
        .button(HidCommand::Menu, ButtonState::Down)
        .await
        .unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    assert!(err.is_not_sent());
    assert!(client.is_connected());

    assert!(blocked.lock().unwrap().1.is_some());
    unblock_writes(&blocked);
    client
        .button(HidCommand::Up, ButtonState::Down)
        .await
        .unwrap();
    let hid = log.lock().unwrap().hid.clone();
    assert_eq!(hid, [(6, 1), (1, 1)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A request that is still in the outbox when the connection closes was not
/// sent.
#[tokio::test]
async fn request_queued_at_close_is_not_sent() {
    let (client, log, blocked) = connect_gated().await;
    block_writes(&client, &blocked).await;
    // `biased` polls the request first, and its first poll queues it.
    let request = client.request(&Silent);
    let fail = async {
        fail_writes(&blocked);
    };
    let (result, ()) = tokio::join!(biased; request, fail);
    let err = result.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    assert!(!client.is_connected());
    // Only writes fail, so the task still closes gracefully.
    log.assert_closes(1).await;
}

/// Pauses the clock, for a test on an in-memory stream only. The paused
/// clock moves only when all tasks wait, so the steps run in the order of
/// their timers, as in real time, but without the delays. A `Watched` wait
/// for an event that needs no timer cannot time out first: the clock does
/// not move until the event has happened.
fn pause_clock() {
    tokio::time::pause();
}

/// A button release that was not sent in time is sent by the drop guard.
#[tokio::test]
async fn hold_release_not_written_is_sent_later() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let hold = client.hold(HidCommand::Select, Duration::from_millis(200));
    let block = async {
        log.wait(|l| !l.hid.is_empty()).await;
        block_writes(&client, &blocked).await;
    };
    let both = async { tokio::join!(hold, block) };
    let (result, ()) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    let err = result.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    unblock_writes(&blocked);
    settle(&client).await;
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A Siri release that was not sent in time is sent later: the key up by
/// its hold, then `_siriStop` by the drop.
#[tokio::test]
async fn siri_release_not_written_is_sent_later() {
    let (client, log, blocked) = connect_gated().await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // The answer to `_siriStart` comes before the writes are blocked.
    settle(&client).await;
    for size in 1..=3 {
        siri.send(&vec![0; size]).await.unwrap();
    }
    block_writes(&client, &blocked).await;
    // The error of the key up, which is the first release message.
    let err = siri.finish().await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    unblock_writes(&blocked);
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "1+2+3", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// Polls `future` once. `None` if it waits.
fn poll_once<F: Future>(future: std::pin::Pin<&mut F>) -> Option<F::Output> {
    use std::task::{Context, Poll, Waker};

    match future.poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => Some(output),
        Poll::Pending => None,
    }
}

/// A `_siriStop` that was not sent in time, after the key up was answered,
/// is sent by the drop.
#[tokio::test]
async fn siri_stop_not_written_is_sent_later() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    siri.send(&[0]).await.unwrap();
    let mut finish = Box::pin(siri.finish());
    // Queues the audio and the key up, and waits for the answer to the key up.
    assert!(poll_once(finish.as_mut()).is_none());
    // The answer to the key up comes before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    let err = finish.await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_siriStop")), "{err}");
    unblock_writes(&blocked);
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "1", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// Requests that were not sent in time do not count as silent timeouts, so
/// the release of a hold is still sent with the default limit.
#[tokio::test]
async fn removed_requests_do_not_close() {
    let (client, log, blocked) =
        connect_gated_with(ClientOptions::default().max_silent_timeouts).await;
    pause_clock();
    let hold = client.hold(HidCommand::Select, Duration::from_millis(300));
    let other = async {
        log.wait(|l| !l.hid.is_empty()).await;
        block_writes(&client, &blocked).await;
        let err = client.request(&Silent).await.unwrap_err();
        assert!(matches!(err, Error::SendTimeout("silent")), "{err}");
    };
    let both = async { tokio::join!(hold, other) };
    let (result, ()) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    let err = result.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    unblock_writes(&blocked);
    settle(&client).await;
    assert!(client.is_connected());
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A press or Siri start that was not sent in time sends no release.
#[tokio::test]
async fn press_not_written_sends_no_release() {
    let (client, log, blocked) = connect_gated().await;
    block_writes(&client, &blocked).await;
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    let err = client
        .hold(HidCommand::Menu, Duration::from_millis(10))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    let err = client.button_down(HidCommand::Up).await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    // The click and the press of the Siri key are removed, so no
    // `_siriStart` and no release are sent.
    let options = companion::SiriOptions::default();
    let err = client.start_siri(&options).await.err().unwrap();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    unblock_writes(&blocked);
    settle(&client).await;
    {
        let log = log.lock().unwrap();
        assert!(log.hid.is_empty(), "{:?}", log.hid);
        assert!(log.siri.is_empty(), "{:?}", log.siri);
    }
    // The next start works.
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// Message with `len` bytes of data, which the fake device ignores.
struct Filler(usize);

impl ratv_companion::message::Outgoing for Filler {
    const ID: &str = "filler";
    fn content(&self, e: &mut Encoder<'_>) {
        e.dict(1, |e| {
            e.str("_d").data(&vec![0; self.0]);
        });
    }
}

/// Releases skip the outbox limit. A press that does not fit sends nothing.
#[tokio::test]
async fn release_queued_when_outbox_full() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    // Boxed, so that its borrow of `client` ends when it is awaited.
    let mut hold = Box::pin(client.hold(HidCommand::Select, Duration::from_millis(50)));
    // Sends the press. The hold is not polled again here after the device
    // has read the press.
    tokio::select! {
        biased;
        () = log.wait(|l| !l.hid.is_empty()) => {}
        result = &mut hold => panic!("hold ended before the press was read: {result:?}"),
    }
    block_writes(&client, &blocked).await;
    let mut queued = 0;
    let err = loop {
        match client.send_event(&Filler(256 * 1024)).await {
            Ok(()) => queued += 1,
            Err(err) => break err,
        }
        assert!(queued < 8, "outbox not full");
    };
    assert!(matches!(err, Error::QueueFull), "{err}");
    let err = client.press(HidCommand::Menu).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    // A tap is a press of Select.
    let err = client.tap().await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    // No lift without a touch.
    let err = client
        .swipe((0.2, 0.5), (0.8, 0.5), Duration::from_millis(50))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    let err = client
        .swipe_direction(SwipeDirection::Left, 0.6, Duration::from_millis(48))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    // A release sent with `touch` does not skip the limit.
    for phase in [TouchPhase::Ended, TouchPhase::Canceled] {
        let err = client.touch(0.5, 0.5, phase).await.unwrap_err();
        assert!(matches!(err, Error::QueueFull), "{phase:?}: {err}");
    }
    // The release request is removed, then the guard queues it again.
    let err = tokio::time::timeout(WAIT_LIMIT, hold)
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    unblock_writes(&blocked);
    // Not `settle`: its request does not fit while the outbox is full.
    log.wait(|l| l.hid.len() >= 2).await;
    // The press that did not fit would come before the release.
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    assert_eq!(log.lock().unwrap().touches, []);
    drop(client);
    log.assert_closes(1).await;
}

/// A Siri packet that does not fit in the outbox is kept and sent with the
/// next call.
#[tokio::test]
async fn siri_audio_kept_when_outbox_full() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // The answer to `_siriStart` comes before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    // One audio event in the outbox, before the outbox is full.
    let before = tokio::time::Instant::now();
    for size in 1..=5 {
        siri.send(&vec![0; size]).await.unwrap();
    }
    // The first event is sent at once, with no timer: a timer would move the
    // paused clock.
    assert_eq!(before.elapsed(), Duration::ZERO);
    let mut queued = 0;
    while client.send_event(&Filler(256 * 1024)).await.is_ok() {
        queued += 1;
        assert!(queued < 8, "outbox not full");
    }
    // Fewer packets than one event are only kept.
    for size in 6..=9 {
        siri.send(&vec![0; size]).await.unwrap();
    }
    let err = siri.send(&[0; 10]).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    unblock_writes(&blocked);
    // The first audio event was in the outbox, so the outbox has room now.
    log.wait(|l| l.siri.len() >= 4).await;
    // A late event is sent with no timer too.
    let before = tokio::time::Instant::now();
    siri.send(&[0; 11]).await.unwrap();
    assert_eq!(before.elapsed(), Duration::ZERO);
    siri.finish().await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri,
        [
            "click",
            "down",
            "start",
            "1+2+3+4+5",
            "6+7+8+9+10",
            "11",
            "up",
            "stop"
        ]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// Without a focused text field, the reads give `None`, and the text edits
/// fail with `NoTextField` and send nothing, also the ones that would send
/// nothing with a field.
#[tokio::test]
async fn no_text_field() {
    let (client, log) = connect_with(Log {
        no_text_field: true,
        ..Log::default()
    })
    .await;
    assert_eq!(client.text().await.unwrap(), None);
    assert_eq!(client.text_field().await.unwrap(), None);
    for result in [
        client.set_text("a").await,
        client.append_text("a").await,
        client.append_text("").await,
        client.clear_text().await,
        client.delete_text(1).await,
        client.delete_text(0).await,
    ] {
        let err = result.unwrap_err();
        assert!(matches!(err, Error::NoTextField), "{err}");
        assert!(err.is_not_sent());
    }
    settle(&client).await;
    assert_eq!(text_labels(&log), [""; 0]);
    drop(client);
    log.assert_closes(1).await;
}

/// A payload of the fake device has the parts that the test chooses, as
/// `text_input::payload` reads them from a text event and from a `_tiStart`
/// answer.
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "one test that checks each part of the payload"
)]
fn fake_text_payload_has_the_chosen_parts() {
    use ratv_companion::text_input::{TextPayload, payload};

    let field = DeviceText {
        before: "ab".into(),
        after: "cd".into(),
        title: "Name".into(),
        secure: true,
    };
    let full = DevicePayload::of(&field);
    let read = |chosen: &DevicePayload| {
        let event = text_event("_tiC", chosen);
        let event = payload(&Message::decode(&event).unwrap());
        let answer = response(1, |e| chosen.content(e));
        assert_eq!(event, payload(&Message::decode(&answer).unwrap()));
        event
    };
    let parts = |chosen: &DevicePayload| read(chosen).unwrap().unwrap();
    let texts = |p: &TextPayload| {
        let document = p.document.as_ref();
        document.map(|d| format!("{}|{}", d.before, d.after))
    };
    let title = |p: &TextPayload| p.traits.as_ref().map(|t| t.title.clone());
    let secure = |chosen: &DevicePayload| parts(chosen).traits.and_then(|t| t.secure);

    // Every part.
    let p = parts(&full);
    assert_eq!(p.version, Some(1));
    assert_eq!(p.uuid, Some(TEXT_SESSION_UUID));
    assert_eq!(texts(&p).as_deref(), Some("ab|cd"));
    assert_eq!(title(&p), Some(Some("Name".into())));
    assert_eq!(secure(&full), Some(true));
    assert_eq!(archive_uuid(&full.archive()), Some(TEXT_SESSION_UUID));

    // `_tiV` 2 and no `_tiV`.
    let chosen = DevicePayload {
        version: Some(2),
        ..full.clone()
    };
    let p = parts(&chosen);
    assert_eq!((p.version, p.uuid, texts(&p)), (Some(2), None, None));
    let chosen = DevicePayload {
        version: None,
        ..full.clone()
    };
    let p = parts(&chosen);
    assert_eq!(p.version, None);
    assert_eq!(texts(&p).as_deref(), Some("ab|cd"));

    // No `_tiD`, and a `_tiD` that is not a plist.
    assert_eq!(read(&DevicePayload::EMPTY), Ok(None));
    let chosen = DevicePayload {
        data: PayloadData::Missing,
        ..full.clone()
    };
    assert_eq!(read(&chosen), Ok(None));
    let chosen = DevicePayload {
        data: PayloadData::NotPlist,
        ..full.clone()
    };
    assert_eq!(
        read(&chosen),
        Err(ratv_companion::Error::InvalidField("_tiD"))
    );

    // The session UUID: missing, of 15 bytes, and another one of 16 bytes.
    for (uuid, expected) in [
        (None, None),
        (Some(vec![7; 15]), None),
        (Some(vec![9; 16]), Some([9; 16])),
    ] {
        let chosen = DevicePayload {
            uuid,
            ..full.clone()
        };
        let p = parts(&chosen);
        assert_eq!(p.uuid, expected);
        assert_eq!(archive_uuid(&chosen.archive()), expected);
        assert_eq!(texts(&p).as_deref(), Some("ab|cd"));
    }

    // The document state: missing, a `$null` text, no text after the cursor.
    let document = |document| DevicePayload {
        document,
        ..full.clone()
    };
    let p = parts(&document(None));
    assert_eq!(texts(&p), None);
    assert_eq!(p.uuid, Some(TEXT_SESSION_UUID));
    let p = parts(&document(Some(DeviceDocument {
        before: Text::Null,
        after: Text::Set("cd".into()),
    })));
    assert_eq!(texts(&p).as_deref(), Some("|cd"));
    let p = parts(&document(Some(DeviceDocument {
        before: Text::Set("ab".into()),
        after: Text::Missing,
    })));
    assert_eq!(texts(&p).as_deref(), Some("ab|"));

    // The document traits: missing, `prompt` and `title`, only `prompt`,
    // neither, and no secure flag.
    let traits = |prompt: Option<&str>, name: Option<&str>, flag| DevicePayload {
        traits: Some(DeviceTraits {
            prompt: prompt.map(str::to_owned),
            title: name.map(str::to_owned),
            secure: flag,
        }),
        ..full.clone()
    };
    let chosen = DevicePayload {
        traits: None,
        ..full.clone()
    };
    assert_eq!(title(&parts(&chosen)), None);
    let chosen = traits(Some("Prompt"), Some("Name"), Some(false));
    assert_eq!(title(&parts(&chosen)), Some(Some("Prompt".into())));
    assert_eq!(secure(&chosen), Some(false));
    let chosen = traits(Some("Prompt"), None, None);
    assert_eq!(title(&parts(&chosen)), Some(Some("Prompt".into())));
    assert_eq!(secure(&chosen), None);
    assert_eq!(title(&parts(&traits(None, None, None))), Some(None));
}

/// The fake device deletes grapheme clusters before the cursor, all of them
/// for a count above their number, inserts at the cursor, and records each
/// operation.
#[test]
fn fake_applies_text_operations() {
    use ratv_companion::text_input::{TextEdit, edit_text};

    let log = Fake::new(Log {
        text_field: DeviceText {
            before: "ae\u{301}\u{1F600}".into(),
            after: "xy".into(),
            ..DeviceText::default()
        },
        ..Log::default()
    });
    // Applies one edit. Returns the texts before and after the cursor.
    let apply = |delete, insert, revision| {
        let edit = TextEdit {
            delete,
            insert,
            revision,
        };
        let data = edit_text(&TEXT_SESSION_UUID, &edit);
        apply_text_operation(&data, Some(TEXT_SESSION_UUID), &log);
        let log = log.lock().unwrap();
        format!("{}|{}", log.text_field.before, log.text_field.after)
    };
    // An emoji of two UTF-16 code units is one cluster.
    assert_eq!(apply(1, "", 5), "ae\u{301}|xy");
    // "e" with U+0301 is one cluster.
    assert_eq!(apply(1, "", 6), "a|xy");
    // The delete comes before the insert.
    assert_eq!(apply(1, "bcd", -7), "bcd|xy");
    assert_eq!(apply(2, "", 8), "b|xy");
    // A count above the length deletes only the text before the cursor.
    assert_eq!(apply(10, "", 9), "|xy");
    assert_eq!(apply(3, "", 10), "|xy");
    // No count and no revision.
    assert_eq!(apply(0, "e", 0), "e|xy");

    let operation = |delete, insert: Option<&str>, revision| TextOperation {
        delete,
        insert: insert.map(str::to_owned),
        revision,
        explicit_autofill: Some(false),
        autofill: Some(false),
    };
    assert_eq!(
        log.lock().unwrap().text_operations,
        [
            operation(Some(1), None, Some(5)),
            operation(Some(1), None, Some(6)),
            operation(Some(1), Some("bcd"), Some(-7)),
            operation(Some(2), None, Some(8)),
            operation(Some(10), None, Some(9)),
            operation(Some(3), None, Some(10)),
            operation(None, Some("e"), None),
        ]
    );
}

/// The fake device fails a text operation whose `targetSessionUUID` is not
/// the session UUID that it sent.
#[test]
#[should_panic(expected = "targetSessionUUID")]
fn fake_fails_text_operation_of_another_session() {
    use ratv_companion::text_input::{TextEdit, edit_text};

    let edit = TextEdit {
        delete: 1,
        insert: "",
        revision: 1,
    };
    let data = edit_text(&[9; 16], &edit);
    apply_text_operation(&data, Some(TEXT_SESSION_UUID), &Fake::default());
}

/// Archive of a text operation for the session of the fake device, whose
/// `RTITextOperations` object also has `key`.
fn text_operation_with(key: &'static str) -> Vec<u8> {
    use ratv_codec::bplist::{self, Value};
    use ratv_companion::text_input::{TextEdit, edit_text};

    let edit = TextEdit {
        delete: 1,
        insert: "",
        revision: 1,
    };
    let data = edit_text(&TEXT_SESSION_UUID, &edit);
    let Value::Dict(mut archive) = bplist::decode(&data).unwrap() else {
        panic!("archive is no dictionary");
    };
    let objects = archive.iter_mut().find(|(name, _)| name == "$objects");
    let Some((_, Value::Array(objects))) = objects else {
        panic!("no $objects array");
    };
    // Object 1 is the root, the `RTITextOperations` object.
    let Value::Dict(ops) = &mut objects[1] else {
        panic!("root is no dictionary");
    };
    assert!(ops.iter().any(|(name, _)| name == "keyboardOutput"));
    // UID 0 is `$null`.
    ops.push((key.into(), Value::Uid(0)));
    Value::Dict(archive).encode()
}

/// The fake device fails a text operation with `inputSourceState`.
#[test]
#[should_panic(expected = "inputSourceState")]
fn fake_fails_text_operation_with_input_source_state() {
    let data = text_operation_with("inputSourceState");
    apply_text_operation(&data, Some(TEXT_SESSION_UUID), &Fake::default());
}

/// The fake device fails a text operation with `textToAssert`.
#[test]
#[should_panic(expected = "textToAssert")]
fn fake_fails_text_operation_with_text_to_assert() {
    let data = text_operation_with("textToAssert");
    apply_text_operation(&data, Some(TEXT_SESSION_UUID), &Fake::default());
}

/// Connects to a fake device, sends `request` and panics with the panic of
/// the device task.
async fn panic_of_device_after<M: companion::Outgoing + Sync>(request: &M) {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    let device = spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    // The request ends when the device task ends and drops its stream.
    let (_, device) = tokio::join!(
        client.request(request),
        tokio::time::timeout(WAIT_LIMIT, device)
    );
    let err = device.unwrap().unwrap_err();
    std::panic::resume_unwind(err.into_panic());
}

/// The fake device fails a `_tiStop` that comes before the close.
#[tokio::test]
#[should_panic(expected = "_tiStop before the close")]
async fn fake_fails_ti_stop_before_the_close() {
    panic_of_device_after(&ratv_companion::message::TextInputStop).await;
}

/// The fake device fails a `_tiStart` that comes after one that it answered
/// in time: the one of the connect.
#[tokio::test]
#[should_panic(expected = "_tiStart after an answered one")]
async fn fake_fails_ti_start_after_an_answered_one() {
    panic_of_device_after(&ratv_companion::message::TextInputStart).await;
}

/// The fake device answers each `_tiStart` as the test plans it for the
/// number of the request, and counts the `_tiStart` and `_tiStop` requests.
/// The first `_tiStart` is the one of the connect.
#[tokio::test]
async fn fake_answers_ti_start_by_request_number() {
    let payload = |before: &str| field_payload(before, "");
    // The answer of the connect.
    let (client, log) = connect_with_field(payload("one")).await;
    assert_eq!(client.text().await.unwrap().as_deref(), Some("one"));
    client.close().await.unwrap();
    assert_eq!(log.lock().unwrap().text_starts, 1);
    assert_eq!(log.lock().unwrap().text_stops, 1);
    log.assert_closes(1).await;

    let (client, log) = connect_with(Log {
        text_start_answers: vec![
            (1, TextStart::Error),
            (2, TextStart::Error),
            (3, TextStart::Silent),
            (
                4,
                TextStart::Held {
                    payload: payload("four"),
                    late: true,
                },
            ),
            (
                5,
                TextStart::Delayed {
                    payload: payload("five"),
                    delay: Duration::from_secs(1),
                    late: false,
                },
            ),
        ],
        ..Log::default()
    })
    .await;
    pause_clock();
    let err = client.text().await.unwrap_err();
    assert!(matches!(err, Error::Companion(_)), "{err}");
    let err = client.text().await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_tiStart")), "{err}");

    // Held until after the limit of the client.
    let err = client.text().await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_tiStart")), "{err}");
    log.lock().unwrap().release(Held::Text);
    log.wait(|l| l.held.is_empty() && l.released.is_empty())
        .await;

    let start = tokio::time::Instant::now();
    assert_eq!(client.text().await.unwrap().as_deref(), Some("five"));
    let waited = start.elapsed();
    assert!(
        (Duration::from_secs(1)..Duration::from_secs(2)).contains(&waited),
        "{waited:?}"
    );
    {
        let log = log.lock().unwrap();
        assert_eq!((log.text_starts, log.text_stops), (5, 0));
    }
    client.close().await.unwrap();
    assert_eq!(log.lock().unwrap().text_stops, 1);
    log.assert_closes(1).await;

    // A request without a planned answer gets the text field of the device.
    let (client, log) = connect_with(failed_start(vec![])).await;
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    assert_eq!(log.lock().unwrap().text_starts, 2);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// The fake device sends a text event only on a session that registered
/// its name and has not removed it. It expects the session UUID of the last
/// payload that it sent, and sends a `_tiC` event after a `_tiC` event of
/// the client only with `echo_text_changes`.
#[tokio::test]
async fn fake_sends_text_events_to_registered_sessions() {
    use ratv_companion::text_input::{TextEdit, TextInputCommand, edit_text};

    let (client, log) = connect().await;
    // Makes the device send `events`, and waits until it handled them.
    let send = async |events: Vec<TextEvent>| {
        log.lock().unwrap().text_events = events;
        log.wait(|l| l.text_events.is_empty()).await;
        // The device answers after it handled the events.
        client.accounts().await.unwrap();
    };
    let event = |id| TextEvent {
        id,
        payload: DevicePayload::EMPTY,
    };
    let delivered = || log.lock().unwrap().sent_text_events.clone();
    let interest = async |key, registered| {
        let name = "_tiC";
        let message = own_message::Interest { key, name };
        client.send_event(&message).await.unwrap();
        log.wait(|l| l.seen.registered(1, name) == registered).await;
    };
    // Sends an edit of the session `uuid` that adds `insert`.
    let edit = async |uuid, insert| {
        let edit = TextEdit {
            delete: 0,
            insert,
            revision: 1,
        };
        let data = edit_text(&uuid, &edit);
        client
            .send_event(&TextInputCommand { data: &data })
            .await
            .unwrap();
        client.accounts().await.unwrap();
    };

    // The connect registered the three names.
    send(TEXT_EVENTS.map(event).to_vec()).await;
    assert_eq!(delivered(), TEXT_EVENTS);
    log.lock().unwrap().sent_text_events.clear();

    // No name is registered.
    for name in TEXT_EVENTS {
        let key = "_deregEvents";
        let message = own_message::Interest { key, name };
        client.send_event(&message).await.unwrap();
        log.wait(|l| !l.seen.registered(1, name)).await;
    }
    send(TEXT_EVENTS.map(event).to_vec()).await;
    assert_eq!(delivered(), [""; 0]);

    // Only `_tiC` is registered. Its payload has another session UUID.
    interest("_regEvents", true).await;
    let other = DevicePayload {
        uuid: Some(vec![9; 16]),
        ..DevicePayload::of(&DeviceText::default())
    };
    let changed = TextEvent {
        id: "_tiC",
        payload: other,
    };
    send(vec![event("_tiStarted"), changed, event("_tiStopped")]).await;
    assert_eq!(delivered(), ["_tiC"]);

    // The device expects the session UUID of that payload, and sends no
    // event back.
    edit([9; 16], "p").await;
    assert_eq!(log.lock().unwrap().text_field.before, "help");
    assert_eq!(delivered(), ["_tiC"]);
    // With the option, it sends a `_tiC` event with the same session UUID.
    log.lock().unwrap().echo_text_changes = true;
    edit([9; 16], "s").await;
    edit([9; 16], "!").await;
    assert_eq!(log.lock().unwrap().text_field.before, "helps!");
    assert_eq!(delivered(), ["_tiC"; 3]);

    // The name is removed.
    interest("_deregEvents", false).await;
    send(vec![event("_tiC")]).await;
    edit([9; 16], "?").await;
    assert_eq!(delivered(), ["_tiC"; 3]);

    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// `close` ends also when the close requests were not sent in time. When
/// the device reads again, it gets them in order, `TVRCSessionStop` before
/// `_sessionStop`.
#[tokio::test]
async fn close_with_stop_not_written() {
    let (client, log, blocked) = connect_gated().await;
    block_writes(&client, &blocked).await;
    pause_clock();
    let close = tokio::spawn({
        let client = client.clone();
        async move { client.close().await }
    });
    // Unblocks after the wait for the close requests (100 ms limit), so
    // the task then sees `close` and all close messages.
    tokio::time::sleep(Duration::from_millis(500)).await;
    unblock_writes(&blocked);
    tokio::time::timeout(WAIT_LIMIT, close)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(!client.is_connected());
    log.assert_closes(1).await;
    assert_eq!(close_labels(&log), CLOSE);
}

/// `close` sends all close messages also when the outbox is full.
#[tokio::test]
async fn close_with_full_outbox_stops_session() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    block_writes(&client, &blocked).await;
    let mut queued = 0;
    let err = loop {
        match client.send_event(&Filler(256 * 1024)).await {
            Ok(()) => queued += 1,
            Err(err) => break err,
        }
        assert!(queued < 8, "outbox not full");
    };
    assert!(matches!(err, Error::QueueFull), "{err}");
    // `biased` polls `close` first, and its first poll queues the close
    // requests.
    let unblock = async {
        unblock_writes(&blocked);
    };
    let (result, ()) = tokio::join!(biased; client.close(), unblock);
    result.unwrap();
    log.assert_closes(1).await;
    assert_eq!(close_labels(&log), CLOSE);
}

/// A write that the device does not read ends at `write_timeout` and closes
/// the connection.
#[tokio::test]
async fn write_ends_at_the_write_timeout() {
    let mut opts = options();
    // Not the default, so the test shows that the option is used.
    opts.write_timeout = Duration::from_secs(3);
    let (client, log, blocked) = connect_gated_options(Fake::default(), opts).await;
    pause_clock();
    let start = tokio::time::Instant::now();
    block_writes(&client, &blocked).await;
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::Timeout)),
        "{reason:?}"
    );
    // The paused clock moves in steps of 1 ms.
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(3), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(3100), "{elapsed:?}");
    log.assert_closes(1).await;
}

/// A connect request that the device does not read ends at `write_timeout`.
/// Connect fails with `Error::Timeout`, as on the MRP path.
#[tokio::test]
async fn connect_write_ends_at_the_write_timeout() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let gate = Gate {
        io: client_io,
        blocked: Blocked::default(),
        // The two writes of pair-verify.
        writes_left: Some(2),
        fail: None,
    };
    let mut opts = options();
    opts.connect_timeout = Some(WAIT_LIMIT);
    // Below the connect step, and not the default.
    opts.write_timeout = Duration::from_secs(3);
    pause_clock();
    let start = tokio::time::Instant::now();
    let err = companion::Client::connect_stream(gate, &creds, &opts)
        .await
        .err()
        .unwrap();
    assert!(matches!(err, Error::Timeout), "{err}");
    assert!(err.is_timeout());
    // The paused clock moves in steps of 1 ms.
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(3), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(3100), "{elapsed:?}");
    log.assert_closes(1).await;
}

/// Connects through a [`Gate`] whose writes fail with `fail` after
/// pair-verify, and returns the error of connect.
async fn connect_with_failing_writes(fail: fn() -> std::io::Error) -> Error {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let gate = Gate {
        io: client_io,
        blocked: Blocked::default(),
        // The two writes of pair-verify.
        writes_left: Some(2),
        fail: Some(fail),
    };
    let opts = options();
    let connect = companion::Client::connect_stream(gate, &creds, &opts);
    let err = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .err()
        .unwrap();
    log.assert_closes(1).await;
    err
}

/// OS error code of a closed connection.
const CLOSED_CODE: i32 = if cfg!(windows) { 10054 } else { 32 };

/// A connect request whose write fails gives the I/O error of the write,
/// with its kind and OS error code.
#[tokio::test]
async fn connect_write_error_is_the_connect_error() {
    let err = connect_with_failing_writes(|| std::io::ErrorKind::ConnectionReset.into()).await;
    let Error::Io(io) = &err else {
        panic!("unexpected {err}");
    };
    assert_eq!(io.kind(), std::io::ErrorKind::ConnectionReset);
    assert_eq!(io.raw_os_error(), None);
    assert!(err.is_transient());
    assert!(!err.is_closed());

    let err = connect_with_failing_writes(|| std::io::Error::from_raw_os_error(CLOSED_CODE)).await;
    let Error::Io(io) = &err else {
        panic!("unexpected {err}");
    };
    assert_eq!(io.raw_os_error(), Some(CLOSED_CODE));
    assert_eq!(
        io.kind(),
        std::io::Error::from_raw_os_error(CLOSED_CODE).kind()
    );
    assert!(err.is_transient());
    assert!(!err.is_closed());
}

/// A frame from the device that is too large, in answer to a connect
/// request, gives the frame error as the error of connect.
#[tokio::test]
async fn connect_frame_error_is_the_connect_error() {
    const LEN: usize = 2 << 20;
    let (creds, controller) = pair().await;
    let (client_io, mut device_io) = tokio::io::duplex(8192);
    let log = Fake::default();
    spawn_fake(&log, async move {
        let mut conn = Connection::new();
        assert!(device_pair_verify(&mut device_io, &mut conn, controller).await);
        read_frame(&mut device_io, &mut conn).await.unwrap();
        // Header of a frame of `LEN` bytes.
        let len = u32::try_from(LEN).unwrap().to_be_bytes();
        let header = [FrameType::E_OPACK.0, len[1], len[2], len[3]];
        device_io.write_all(&header).await.unwrap();
        // Keeps the stream open until the client closes it.
        let _ = device_io.read_to_end(&mut Vec::new()).await;
    });
    let opts = options();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let err = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .err()
        .unwrap();
    assert!(
        matches!(
            err,
            Error::Companion(ratv_companion::Error::FrameTooLarge(LEN))
        ),
        "{err}"
    );
    assert!(err.is_too_large());
    assert!(!err.is_closed());
}

/// A pairing write that the device does not read ends at
/// `PairOptions::timeout`.
#[tokio::test]
async fn pairing_write_ends_at_the_pairing_timeout() {
    let (client_io, _device_io) = tokio::io::duplex(8192);
    let blocked = Blocked::default();
    blocked.lock().unwrap().0 = true;
    let gate = Gate {
        io: client_io,
        blocked,
        writes_left: None,
        fail: None,
    };
    let mut options = PairOptions::default();
    // Not the default, so the test shows that the option is used.
    options.timeout = Duration::from_secs(3);
    pause_clock();
    let start = tokio::time::Instant::now();
    let err = companion::pair_stream(gate, &options).await.err().unwrap();
    assert!(matches!(err.root_cause(), Error::Timeout), "{err}");
    // The paused clock moves in steps of 1 ms.
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(3), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(3100), "{elapsed:?}");
}

/// A NaN touch coordinate is sent as 0.
#[tokio::test]
async fn nan_touch_coordinate_is_sent_as_zero() {
    let (client, log) = connect().await;
    client
        .touch(f64::NAN, 0.5, TouchPhase::Began)
        .await
        .unwrap();
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().touches, [(0, 500, 1)]);
}

/// A close after a silent timeout, while the write waits, is a clean close.
#[tokio::test]
async fn close_while_stalled() {
    let (client, log, blocked) = connect_gated_with(1).await;
    blocked.lock().unwrap().0 = true;
    // Taken by the task, so it counts as a silent timeout.
    let err = client.request(&Silent).await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("silent")), "{err}");
    pause_clock();
    let close = tokio::spawn({
        let client = client.clone();
        async move { client.close().await }
    });
    // The close requests (one 100 ms limit) must end before the write does.
    tokio::time::sleep(Duration::from_millis(500)).await;
    unblock_writes(&blocked);
    tokio::time::timeout(WAIT_LIMIT, close)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(reason.is_none(), "{reason:?}");
    log.assert_closes(1).await;
}

/// A `_sessionStop` without an answer is a clean close.
#[tokio::test]
async fn close_without_stop_reply() {
    let (client, log, _blocked) = connect_gated_with(1).await;
    log.lock().unwrap().no_stop_reply = true;
    tokio::time::timeout(WAIT_LIMIT, client.close())
        .await
        .unwrap()
        .unwrap();
    assert!(log.lock().unwrap().session_stopped);
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(reason.is_none(), "{reason:?}");
    log.assert_closes(1).await;
}

/// Event receivers close with the connection, also ones made after it.
#[tokio::test]
async fn events_close_with_connection() {
    let (client, log) = connect().await;
    let mut before = client.events();
    client.close().await.unwrap();
    let err = tokio::time::timeout(WAIT_LIMIT, before.recv())
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(
        err,
        tokio::sync::broadcast::error::RecvError::Closed
    ));
    let mut after = client.events();
    let after = tokio::time::timeout(WAIT_LIMIT, after.recv()).await;
    assert!(after.unwrap().is_err());
    log.assert_closes(1).await;
}

/// A close dropped while `_sessionStop` waits still closes.
#[tokio::test]
async fn close_dropped_still_closes() {
    let (client, log, _blocked) = connect_gated_with(1).await;
    log.lock().unwrap().no_stop_reply = true;
    // Drops the close after the device has read `_sessionStop`. `biased`
    // checks the wait first, so a close that ends at the same time does not
    // fail the test.
    tokio::select! {
        biased;
        () = log.wait(|l| l.session_stopped) => {}
        result = client.close() => panic!("close ended: {result:?}"),
    }
    tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(!client.is_connected());
    log.assert_closes(1).await;
}

/// With `max_silent_timeouts` 1, the first timeout without data closes.
#[tokio::test]
async fn one_silent_timeout_closes() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut opts = options();
    opts.timeout = Duration::from_millis(100);
    opts.connect_timeout = Some(WAIT_LIMIT);
    opts.max_silent_timeouts = 1;
    let client = companion::Client::connect_stream(client_io, &creds, &opts)
        .await
        .unwrap();
    let err = client.request(&Silent).await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("silent")), "{err}");
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    log.assert_closes(1).await;
}

/// Requests that time out at the same time count as one silent timeout.
#[tokio::test]
async fn overlapping_silent_timeouts_count_once() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut opts = options();
    opts.timeout = Duration::from_millis(100);
    opts.connect_timeout = Some(WAIT_LIMIT);
    opts.max_silent_timeouts = 2;
    let client = companion::Client::connect_stream(client_io, &creds, &opts)
        .await
        .unwrap();
    pause_clock();
    let both = async { tokio::join!(client.request(&Silent), client.request(&Silent)) };
    let (a, b) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    for err in [a.unwrap_err(), b.unwrap_err()] {
        assert!(matches!(err, Error::NoAnswer("silent")), "{err}");
    }
    // A wait for a close that must not come. The paused clock moves only
    // when all tasks wait, so the task has handled the timeouts when this
    // sleep ends.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(client.is_connected());
    let err = tokio::time::timeout(WAIT_LIMIT, client.request(&Silent))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::NoAnswer("silent")), "{err}");
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    log.assert_closes(1).await;
}

#[tokio::test]
async fn zero_silent_timeouts_keep_connection() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut opts = options();
    opts.timeout = Duration::from_millis(50);
    opts.connect_timeout = Some(WAIT_LIMIT);
    opts.max_silent_timeouts = 0;
    let client = companion::Client::connect_stream(client_io, &creds, &opts)
        .await
        .unwrap();
    pause_clock();
    for _ in 0..3 {
        let err = tokio::time::timeout(WAIT_LIMIT, client.request(&Silent))
            .await
            .unwrap()
            .unwrap_err();
        assert!(matches!(err, Error::NoAnswer("silent")), "{err}");
    }
    // A wait for a close that must not come. The paused clock moves only
    // when all tasks wait, so the task has handled the timeouts when this
    // sleep ends.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(client.is_connected());
    client.press(HidCommand::Up).await.unwrap();
    drop(client);
    log.assert_closes(1).await;
}

#[tokio::test]
async fn verify_with_unknown_credentials_fails() {
    let (creds, controller) = pair().await;
    // Different client key: the device rejects the M3 signature.
    let creds = Credentials::new(
        *creds.accessory_ltpk(),
        [1u8; 32].into(),
        creds.accessory_id().to_vec(),
        creds.client_id().to_vec(),
    );
    // Pair-verify fails, so no session starts and no close check is needed.
    // The fake closes first here; the MRP fake waits for the client close.
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let err = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Hap(ratv_hap::Error::Device(_))),
        "{err}"
    );
    assert!(err.is_auth(), "{err}");
    assert!(!err.is_other_device(), "{err}");
}

#[tokio::test]
async fn verify_with_other_device_fails() {
    let (creds, controller) = pair().await;
    let creds = Credentials::new(
        *creds.accessory_ltpk(),
        [1u8; 32].into(),
        b"58:55:CA:00:00:03".to_vec(),
        creds.client_id().to_vec(),
    );
    // Pair-verify fails, so no session starts and no close check is needed.
    // The fake closes first here; the MRP fake waits for the client close.
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let err = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap_err();
    assert!(err.is_other_device(), "{err}");
    assert!(!err.is_auth(), "{err}");
}

/// Accepts connections on `listener` and keeps them open without an answer
/// while `client` runs. Returns the result of `client` and the number of
/// connections.
async fn count_connects<T>(listener: TcpListener, client: impl Future<Output = T>) -> (T, usize) {
    let mut open = Vec::new();
    tokio::pin!(client);
    let result = loop {
        tokio::select! {
            biased;
            accepted = listener.accept() => open.push(accepted.unwrap().0),
            result = &mut client => break result,
        }
    };
    loop {
        // Own limit: a connect that must not come. Each attempt connects
        // before the client gives up on it, and none starts after the client
        // returns.
        let accepted = tokio::time::timeout(Duration::from_millis(50), listener.accept()).await;
        let Ok(Ok((s, _))) = accepted else {
            break;
        };
        open.push(s);
    }
    (result, open.len())
}

#[tokio::test]
async fn connect_timeout_limits_pair_verify() {
    let (creds, _) = pair().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut options = options();
    options.timeout = Duration::from_secs(30);
    options.connect_timeout = Some(Duration::from_millis(100));
    let start = Instant::now();
    let (result, connects) =
        count_connects(listener, companion::Client::connect(addr, &creds, &options)).await;
    let err = result.unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(err.to_string(), "pair-verify M2: timed out");
    assert_eq!(connects, 1);
}

#[tokio::test]
async fn stalled_connect_starts_again() {
    let (creds, controller) = pair().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Fake::default();
    spawn_fake(&log, {
        let log = log.clone();
        async move {
            // The first connection gets no answer.
            let (_silent, _) = listener.accept().await.unwrap();
            let (tcp, _) = listener.accept().await.unwrap();
            device_session(tcp, controller, log).await;
        }
    });
    let mut options = options();
    options.stall_timeout = Some(Duration::from_millis(200));
    let start = Instant::now();
    let client = companion::Client::connect(addr, &creds, &options)
        .await
        .unwrap();
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_millis(200), "{elapsed:?}");
    // Far below the connect limit, also on a slow machine.
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    drop(client);
    log.assert_closes(1).await;
}

#[tokio::test]
async fn stalled_connect_starts_again_only_once() {
    let (creds, _) = pair().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mut options = options();
    options.timeout = Duration::from_millis(300);
    options.stall_timeout = Some(Duration::from_millis(100));
    let (result, connects) =
        count_connects(listener, companion::Client::connect(addr, &creds, &options)).await;
    let err = result.unwrap_err();
    assert_eq!(err.to_string(), "pair-verify M2: timed out");
    assert_eq!(connects, 2);
}

#[tokio::test]
async fn hold_released_when_canceled() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    let hold = client.hold(HidCommand::Select, Duration::from_secs(10));
    // Drops the hold after the device has read the press, while the press
    // still waits for its answer.
    tokio::select! {
        biased;
        () = log.wait(|l| !l.hid.is_empty()) => {}
        result = hold => panic!("hold ended: {result:?}"),
    }
    assert_released(&log).await;
    drop(client);
    log.assert_closes(1).await;
}

/// A hold dropped in its sleep sends the release.
#[tokio::test]
async fn hold_released_when_canceled_in_sleep() {
    let (client, log) = connect().await;
    pause_clock();
    let hold = client.hold(HidCommand::Select, Duration::from_secs(10));
    // Own limit: the paused clock moves only when all tasks wait, so the
    // press is answered first, and the hold is dropped in its sleep.
    let result = tokio::time::timeout(Duration::from_millis(100), hold).await;
    assert!(result.is_err());
    assert_released(&log).await;
    drop(client);
    log.assert_closes(1).await;
}

/// Waits for a press and its release from a dropped hold.
async fn assert_released(log: &Watched<Log>) {
    log.wait(|l| l.hid.len() >= 2).await;
    let hid = log.lock().unwrap().hid.clone();
    // Down, then up from the dropped future.
    assert_eq!(hid.len(), 2, "{hid:?}");
    assert_eq!((hid[0].0, hid[0].1, hid[1].1), (hid[1].0, 1, 2));
}

#[tokio::test]
async fn double_tap_sends_two_clicks() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    client.double_tap(HidCommand::Home).await.unwrap();
    let hid = log.lock().unwrap().hid.clone();
    assert_eq!(hid, [(7, 1), (7, 2), (7, 1), (7, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A `ButtonHold` sends the release with `release` and when dropped.
#[tokio::test]
async fn button_hold_released_by_release_and_drop() {
    let (client, log) = connect().await;
    let hold = client.button_down(HidCommand::Select).await.unwrap();
    assert_eq!(hold.command(), HidCommand::Select);
    assert_eq!(log.lock().unwrap().hid, [(6, 1)]);
    hold.release().await.unwrap();
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    let hold = client.button_down(HidCommand::Menu).await.unwrap();
    drop(hold);
    log.wait(|l| l.hid.len() >= 4).await;
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2), (5, 1), (5, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A `ButtonHold` keeps the connection open after the other clones are
/// dropped. Its drop sends the release before the connection closes.
#[tokio::test]
async fn button_hold_keeps_connection() {
    let (client, log) = connect().await;
    let hold = client.button_down(HidCommand::Up).await.unwrap();
    drop(client);
    let stop = log.wait(|l| l.session_stopped);
    // Own limit: a session stop that must not come. Without the clone in
    // the hold, the drop would stop the session at once.
    let waited = tokio::time::timeout(Duration::from_millis(100), stop).await;
    assert!(waited.is_err());
    drop(hold);
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().hid, [(1, 1), (1, 2)]);
}

/// The device does not answer a screensaver press, so `button_down` and
/// `release` only queue it.
#[tokio::test]
async fn screensaver_hold_does_not_wait() {
    let (client, log) = connect().await;
    pause_clock();
    let short = Duration::from_millis(100);
    // Own limit: shorter than the request timeout. A press that waits for
    // the answer that never comes would end it.
    let down = tokio::time::timeout(short, client.button_down(HidCommand::Screensaver)).await;
    let hold = down.unwrap().unwrap();
    // Own limit: the same for the release.
    let up = tokio::time::timeout(short, hold.release()).await;
    up.unwrap().unwrap();
    log.wait(|l| l.hid.len() >= 2).await;
    assert_eq!(log.lock().unwrap().hid, [(11, 1), (11, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// The device does not answer the screensaver button, so `button` only
/// queues its down and up events. They neither wait nor count as silent
/// timeouts, so the connection stays open.
#[tokio::test]
async fn screensaver_button_does_not_wait() {
    let (client, log) = connect().await;
    pause_clock();
    let short = Duration::from_millis(100);
    for state in [ButtonState::Down, ButtonState::Up] {
        // Own limit: shorter than the request timeout. A call that waits for
        // the answer that never comes would end it.
        let sent = tokio::time::timeout(short, client.button(HidCommand::Screensaver, state)).await;
        sent.unwrap().unwrap();
    }
    log.wait(|l| l.hid.len() >= 2).await;
    assert_eq!(log.lock().unwrap().hid, [(11, 1), (11, 2)]);
    client.press(HidCommand::Select).await.unwrap();
    assert!(client.is_connected());
    drop(client);
    log.assert_closes(1).await;
}

/// A double tap of the screensaver button only queues its 4 events.
#[tokio::test]
async fn screensaver_double_tap_does_not_wait() {
    let (client, log) = connect().await;
    pause_clock();
    let tap = Duration::from_millis(100);
    // Own limit: shorter than the request timeout. A call that waits for the
    // answer that never comes would end it.
    let sent = tokio::time::timeout(tap, client.double_tap(HidCommand::Screensaver)).await;
    sent.unwrap().unwrap();
    log.wait(|l| l.hid.len() >= 4).await;
    assert_eq!(
        log.lock().unwrap().hid,
        [(11, 1), (11, 2), (11, 1), (11, 2)]
    );
    assert!(client.is_connected());
    drop(client);
    log.assert_closes(1).await;
}

/// The release from a dropped `ButtonHold` skips the outbox limit.
#[tokio::test]
async fn button_hold_released_when_outbox_full() {
    let (client, log, blocked) = connect_gated().await;
    let hold = client.button_down(HidCommand::Up).await.unwrap();
    block_writes(&client, &blocked).await;
    let mut queued = 0;
    let err = loop {
        match client.send_event(&Filler(256 * 1024)).await {
            Ok(()) => queued += 1,
            Err(err) => break err,
        }
        assert!(queued < 8, "outbox not full");
    };
    assert!(matches!(err, Error::QueueFull), "{err}");
    drop(hold);
    unblock_writes(&blocked);
    log.wait(|l| l.hid.len() >= 2).await;
    assert_eq!(log.lock().unwrap().hid, [(1, 1), (1, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A double tap whose first press does not fit in the outbox sends no
/// release.
#[tokio::test]
async fn double_tap_not_pressed_sends_no_release() {
    let (client, log, blocked) = connect_gated().await;
    // Its release skips the outbox limit and marks the end.
    let hold = client.button_down(HidCommand::Select).await.unwrap();
    block_writes(&client, &blocked).await;
    let mut queued = 0;
    while client.send_event(&Filler(256 * 1024)).await.is_ok() {
        queued += 1;
        assert!(queued < 8, "outbox not full");
    }
    let err = client.double_tap(HidCommand::Up).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    drop(hold);
    unblock_writes(&blocked);
    // A release from the double tap would come before the one of the hold.
    log.wait(|l| l.hid.len() >= 2).await;
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

#[tokio::test]
async fn too_large_message_fails_and_connection_stays() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    let url = "a".repeat(ratv_companion::MAX_MESSAGE_LEN);
    match client.open_url(&url).await.unwrap_err() {
        Error::Companion(ratv_companion::Error::FrameTooLarge(len)) => {
            assert!(len > ratv_companion::MAX_MESSAGE_LEN);
        }
        other => panic!("unexpected {other}"),
    }
    // Text that is too large: nothing is sent, and the kept field stays.
    let err = client.set_text(&url).await.unwrap_err();
    assert!(err.is_too_large(), "{err}");
    match err {
        Error::Companion(ratv_companion::Error::FrameTooLarge(len)) => {
            assert!(len > ratv_companion::MAX_MESSAGE_LEN);
        }
        other => panic!("unexpected {other}"),
    }
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    settle(&client).await;
    assert_eq!(log.lock().unwrap().text_operations, []);
    client.double_tap(HidCommand::Home).await.unwrap();
    assert_eq!(log.lock().unwrap().hid.len(), 4);
    drop(client);
    log.assert_closes(1).await;
}

#[tokio::test]
async fn swipe_lifted_when_canceled() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    let swipe = client.swipe((0.5, 0.5), (0.5, 0.1), Duration::from_secs(10));
    // Drops the swipe after the device has read the press and one move.
    tokio::select! {
        biased;
        () = log.wait(|l| l.touches.len() >= 2) => {}
        result = swipe => panic!("swipe ended: {result:?}"),
    }
    log.wait(|l| l.touches.last().is_some_and(|t| t.2 == 4))
        .await;
    let touches = log.lock().unwrap().touches.clone();
    let phases: Vec<_> = touches.iter().map(|t| t.2).collect();
    // Press (1), moves (2), then release (4) from the dropped future.
    assert_eq!(phases.first(), Some(&1), "{touches:?}");
    assert_eq!(phases.last(), Some(&4), "{touches:?}");
    let moves = &phases[1..phases.len() - 1];
    assert!(moves.iter().all(|&p| p == 2), "{touches:?}");
    // The time does not go back inside a swipe.
    let times = log.lock().unwrap().touch_times.clone();
    assert_eq!(times.len(), touches.len());
    assert!(times.windows(2).all(|w| w[0] <= w[1]), "{times:?}");
    // Lifted at the last point sent, not at the end of the swipe.
    let [.., last, up] = touches[..] else {
        panic!("{touches:?}");
    };
    assert_eq!((up.0, up.1), (last.0, last.1), "{touches:?}");
    drop(client);
    log.assert_closes(1).await;
}

/// A swipe whose move does not fit in the outbox lifts the finger at the
/// last point sent.
#[tokio::test]
async fn swipe_lifted_when_move_not_queued() {
    let (client, log, blocked) = connect_gated().await;
    // Boxed, so that its borrow of `client` ends when it is awaited.
    let mut swipe = Box::pin(client.swipe((0.5, 0.5), (0.5, 0.1), Duration::from_secs(10)));
    // Sends the press. The swipe is not polled again here after the device
    // has read the press.
    tokio::select! {
        biased;
        () = log.wait(|l| !l.touches.is_empty()) => {}
        result = &mut swipe => panic!("swipe ended before the press was read: {result:?}"),
    }
    block_writes(&client, &blocked).await;
    let mut queued = 0;
    while client.send_event(&Filler(256 * 1024)).await.is_ok() {
        queued += 1;
        assert!(queued < 8, "outbox not full");
    }
    let err = tokio::time::timeout(WAIT_LIMIT, swipe)
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    unblock_writes(&blocked);
    log.wait(|l| l.touches.last().is_some_and(|t| t.2 == 4))
        .await;
    let touches = log.lock().unwrap().touches.clone();
    let [.., last, up] = touches[..] else {
        panic!("{touches:?}");
    };
    assert_eq!((up.0, up.1), (last.0, last.1), "{touches:?}");
    drop(client);
    log.assert_closes(1).await;
}

/// The wire values of a swipe by direction: a press at the start point of
/// the direction, moves with `_tPh` 2 toward the edge, and a release at the
/// point of the last move.
#[tokio::test]
async fn swipe_direction_wire_values() {
    let (client, log) = connect().await;
    client
        .swipe_direction(SwipeDirection::Left, 0.6, Duration::from_millis(48))
        .await
        .unwrap();
    client.close().await.unwrap();
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    assert_eq!(
        log.touches,
        [
            (800, 500, 1),
            (600, 500, 2),
            (400, 500, 2),
            (200, 500, 2),
            (200, 500, 4)
        ]
    );
    assert!(
        log.touch_times.windows(2).all(|w| w[0] <= w[1]),
        "{:?}",
        log.touch_times
    );
}

/// A swipe by direction whose future is dropped inside its second stroke
/// lifts the finger one time, at the last point sent. The first stroke has
/// its own release and gets no other.
#[tokio::test]
async fn swipe_direction_lifted_when_canceled_in_second_stroke() {
    let (client, log) = connect().await;
    pause_clock();
    // 60 moves: 40 in the first stroke and 20 in the second.
    let swipe = client.swipe_direction(SwipeDirection::Right, 1.2, Duration::from_millis(960));
    // Drops the swipe after the device has read a move of the second stroke.
    tokio::select! {
        biased;
        () = log.wait(|l| {
            let presses = l.touches.iter().filter(|t| t.2 == 1).count();
            presses == 2 && l.touches.last().is_some_and(|t| t.2 == 2)
        }) => {}
        result = swipe => panic!("swipe ended: {result:?}"),
    }
    log.wait(|l| l.touches.iter().filter(|t| t.2 == 4).count() == 2)
        .await;
    let touches = log.lock().unwrap().touches.clone();
    let ups: Vec<_> = touches.iter().filter(|t| t.2 == 4).collect();
    assert_eq!(ups.len(), 2, "{touches:?}");
    // The release of the first stroke is at the edge.
    assert_eq!(ups[0], &(1000, 500, 4), "{touches:?}");
    // Lifted at the last point sent, not at the end of the swipe.
    let [.., last, up] = touches[..] else {
        panic!("{touches:?}");
    };
    assert_eq!((last.2, up.2), (2, 4), "{touches:?}");
    assert_eq!((up.0, up.1), (last.0, last.1), "{touches:?}");
    assert!(up.0 < 600, "{touches:?}");
    drop(client);
    log.assert_closes(1).await;
}

/// A swipe by direction whose move does not fit in the outbox fails with
/// `Error::QueueFull` and still queues the release of its stroke.
#[tokio::test]
async fn swipe_direction_lifted_when_move_not_queued() {
    let (client, log, blocked) = connect_gated().await;
    // Boxed, so that its borrow of `client` ends when it is awaited.
    let mut swipe =
        Box::pin(client.swipe_direction(SwipeDirection::Right, 0.6, Duration::from_secs(10)));
    // Sends the press. The swipe is not polled again here after the device
    // has read the press.
    tokio::select! {
        biased;
        () = log.wait(|l| !l.touches.is_empty()) => {}
        result = &mut swipe => panic!("swipe ended before the press was read: {result:?}"),
    }
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = tokio::time::timeout(WAIT_LIMIT, swipe)
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    unblock_writes(&blocked);
    log.wait(|l| l.touches.last().is_some_and(|t| t.2 == 4))
        .await;
    let touches = log.lock().unwrap().touches.clone();
    assert_eq!(touches.first(), Some(&(200, 500, 1)), "{touches:?}");
    assert_eq!(
        touches.iter().filter(|t| t.2 == 4).count(),
        1,
        "{touches:?}"
    );
    let [.., last, up] = touches[..] else {
        panic!("{touches:?}");
    };
    assert_eq!((up.0, up.1, up.2), (last.0, last.1, 4), "{touches:?}");
    drop(client);
    log.assert_closes(1).await;
}

/// After `close`, a swipe by direction fails with `Error::Closed` and sends
/// nothing. A distance of zero sends nothing and returns `Ok`.
#[tokio::test]
async fn swipe_direction_after_close() {
    let (client, log) = connect().await;
    client.close().await.unwrap();
    let err = client
        .swipe_direction(SwipeDirection::Left, 0.6, Duration::from_millis(48))
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    client
        .swipe_direction(SwipeDirection::Left, 0.0, Duration::from_millis(48))
        .await
        .unwrap();
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().touches, []);
}

/// A tap is Select down and up, and no touch event.
#[tokio::test]
async fn tap_presses_select() {
    let (client, log) = connect().await;
    client.tap().await.unwrap();
    client.close().await.unwrap();
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    assert_eq!(log.hid, [(6, 1), (6, 2)]);
    assert_eq!(log.touches, []);
}

/// On a device that answers no `_hidC` request, `tap` does not return `Ok`:
/// it fails as `press` of Select does.
#[tokio::test]
async fn tap_without_answers() {
    let log = Log {
        silent_keys: vec![(6, 1), (6, 2)],
        ..Log::default()
    };
    let (client, log) = connect_short(log, 0).await;
    pause_clock();
    let tap = tokio::time::timeout(WAIT_LIMIT, client.tap())
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(tap, Error::NoAnswer("_hidC")), "{tap}");
    let press = tokio::time::timeout(WAIT_LIMIT, client.press(HidCommand::Select))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(press, Error::NoAnswer("_hidC")), "{press}");
    {
        let log = log.lock().unwrap();
        assert_eq!(log.hid, [(6, 1), (6, 2), (6, 1), (6, 2)]);
        assert_eq!(log.touches, []);
    }
    drop(client);
    log.assert_closes(1).await;
}

/// `touch` sends one event for each call and waits for no answer. The
/// phases have the wire values of Apple.
#[tokio::test]
async fn touch_sends_each_phase() {
    let (client, log) = connect().await;
    client.touch(0.5, 0.5, TouchPhase::Began).await.unwrap();
    client.touch(0.5, 0.5, TouchPhase::Ended).await.unwrap();
    settle(&client).await;
    assert_eq!(log.lock().unwrap().touches, [(500, 500, 1), (500, 500, 4)]);
    client.touch(0.5, 0.5, TouchPhase::Canceled).await.unwrap();
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().touches[2], (500, 500, 5));
}

/// Touch coordinates are limited to the touch area and cut toward zero.
#[tokio::test]
async fn touch_coordinates_are_cut() {
    let (client, log) = connect().await;
    client
        .touch(1.5, f64::NAN, TouchPhase::Began)
        .await
        .unwrap();
    client
        .touch(0.9999, 0.0006, TouchPhase::Ended)
        .await
        .unwrap();
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().touches, [(1000, 0, 1), (999, 0, 4)]);
}

/// A touch event is sent also when the device did not answer `_touchStart`.
#[tokio::test]
async fn touch_is_sent_without_touch_start_answer() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        touch_start: TouchStartAnswer::Silent,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    // The connect waits for the `_touchStart` answer up to its step limit.
    pause_clock();
    let opts = step_options();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    client.touch(0.5, 0.5, TouchPhase::Began).await.unwrap();
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().touches, [(500, 500, 1)]);
}

/// The `_ns` of a touch event does not start again with a new connection.
#[tokio::test]
async fn touch_time_does_not_start_again_with_a_connection() {
    let (first, first_log) = connect().await;
    // Own limit: a short real wait. With a clock that starts at each
    // connect, the event of the second connection gets a smaller `_ns`.
    tokio::time::sleep(Duration::from_millis(100)).await;
    first.touch(0.5, 0.5, TouchPhase::Began).await.unwrap();
    let (second, second_log) = connect().await;
    second.touch(0.5, 0.5, TouchPhase::Began).await.unwrap();
    first.close().await.unwrap();
    second.close().await.unwrap();
    first_log.assert_closes(1).await;
    second_log.assert_closes(1).await;
    let first = first_log.lock().unwrap().touch_times.clone();
    let second = second_log.lock().unwrap().touch_times.clone();
    assert_eq!((first.len(), second.len()), (1, 1));
    assert!(second[0] >= first[0], "{first:?} {second:?}");
}

/// After the first event, a `touch` call allocates nothing. The counter is
/// per thread.
#[tokio::test]
async fn touch_allocations() {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use allocation_counter::measure;

    let (client, log) = connect().await;
    // The first event sizes the buffers.
    client.touch(0.0, 0.5, TouchPhase::Began).await.unwrap();
    log.wait(|l| l.touches.len() == 1).await;
    let mut time = log.lock().unwrap().touch_times[0];
    for (events, x) in (2..).zip([100, 200, 300, 400]) {
        let info = measure(|| {
            let touch = pin!(client.touch(f64::from(x) / 1000.0, 0.5, TouchPhase::Moved));
            // The event is only queued: nothing waits.
            let poll = touch.poll(&mut Context::from_waker(Waker::noop()));
            assert!(matches!(poll, Poll::Ready(Ok(()))));
        });
        // The device got the event of this call.
        log.wait(|l| l.touches.len() == events).await;
        let (touch, sent) = {
            let log = log.lock().unwrap();
            (log.touches[events - 1], log.touch_times[events - 1])
        };
        assert_eq!(touch, (i64::from(x), 500, 2));
        assert!(sent >= time, "{sent} < {time}");
        time = sent;
        assert_eq!(info.count_total, 0, "touch allocated {info:?}");
    }
    client.touch(0.4, 0.5, TouchPhase::Ended).await.unwrap();
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

async fn connect() -> (companion::Client, Fake) {
    connect_with(Log::default()).await
}

async fn connect_with(log: Log) -> (companion::Client, Fake) {
    let (creds, controller) = pair().await;
    let log = Fake::new(log);
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    (client, log)
}

/// A fake device that makes the connection use the media control form
/// `form`: it answers the `FetchMediaControlStatus` of the connect with its
/// flags, or with the error of a request without a handler.
fn log_in(form: MediaForm) -> Log {
    let media_fetch = match form {
        MediaForm::Status => MediaFetch::Flags,
        MediaForm::Legacy => MediaFetch::Refuse,
    };
    Log {
        media_fetch,
        ..Log::default()
    }
}

/// Like [`connect`], with a connection in the media control form `form`.
async fn connect_in(form: MediaForm) -> (companion::Client, Fake) {
    connect_with(log_in(form)).await
}

/// Waits until `client` has media control flags. In the legacy form the
/// first flags can come after the connect returned. `events` is a receiver
/// from right after the connect, so it gets the flags event if the flags
/// are not there yet.
async fn wait_for_flags(
    client: &companion::Client,
    events: &mut tokio::sync::broadcast::Receiver<Event>,
) {
    while client.media_controls().is_none() {
        let event = tokio::time::timeout(WAIT_LIMIT, events.recv()).await;
        event.unwrap().unwrap();
    }
}

/// The media commands that the device got, without volume reads and
/// changes: the code and the form of each.
fn media_commands(log: &Watched<Log>) -> Vec<(i64, MediaForm)> {
    let log = log.lock().unwrap();
    let forms = log.media_forms.iter().copied();
    log.media.iter().copied().zip(forms).collect()
}

/// Number of messages with the identifier `id` that the device got.
fn count_of(log: &Watched<Log>, id: &str) -> usize {
    let log = log.lock().unwrap();
    log.seen.messages.iter().filter(|m| m.id == id).count()
}

/// Labels of the start messages in the status form of media control: the
/// order of the iPhone remote, then the touch start, the three text
/// registrations and the text start after the `TVRCSessionStart` answer.
const START: [&str; 19] = [
    "_systemInfo",
    "_sessionStart",
    "TVRCSessionStart",
    "_interest +MediaControlStatus",
    "FetchMediaControlStatus",
    "_interest +SiriStatus",
    "FetchSiriStatus",
    "FetchAttentionState",
    "_interest +TVSystemStatus",
    "_interest +SystemStatus",
    "_interest +SupportedActions",
    "FetchSupportedActionsEvent",
    "_interest +NowPlayingInfo",
    "FetchCurrentNowPlayingInfoEvent",
    "_touchStart",
    "_interest +_tiStarted",
    "_interest +_tiStopped",
    "_interest +_tiC",
    "_tiStart",
];

/// Number of start messages that the connect queues at once: the ones of
/// [`START`] before `_touchStart`.
const QUEUED_AT_ONCE: usize = 14;

/// [`Seen::labels`] of the fake device so far.
fn labels(log: &Watched<Log>) -> Vec<String> {
    log.lock().unwrap().seen.labels()
}

/// Options with a connect step limit of 5 s.
fn step_options() -> ClientOptions {
    let mut options = options();
    options.connect_timeout = Some(Duration::from_secs(5));
    options
}

/// The start messages follow the order of the iPhone remote, with one
/// `_interest` event for each name and no `_siriEndpoint` registration.
/// `_systemInfo` has the values of the iPhone remote.
#[tokio::test]
async fn start_messages_follow_iphone_order() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    assert_eq!(labels(&log), START);
    {
        let l = log.lock().unwrap();
        let interests: Vec<_> = l
            .seen
            .messages
            .iter()
            .filter(|m| m.id == "_interest")
            .collect();
        // The transaction id starts at a random 32-bit value. A start below
        // 2^16 comes with odds of about 2^-16.
        let high = l
            .seen
            .messages
            .iter()
            .any(|m| m.xid.is_some_and(|x| x > 0xFFFF));
        assert!(high, "{:?}", l.seen.messages);
        assert_eq!(interests.len(), 9);
        for m in interests {
            let names = m.register.as_deref().unwrap();
            assert_eq!(names.len(), 1, "{m:?}");
            assert_ne!(names[0], "_siriEndpoint");
            // The device answers the fetch: the status form.
            assert_ne!(names[0], "_iMC");
            assert_eq!(m.deregister, None, "{m:?}");
        }
        let info = &l.seen.system_infos[0];
        let text = |key: &str| info.get(key).and_then(Value::as_str);
        let id = std::str::from_utf8(creds.client_id()).unwrap();
        assert_eq!(text("_idsID"), Some(id));
        assert_eq!(text("_sv"), Some("715.2"));
        assert_eq!(text("_clSrv"), Some("com.apple.tvremoteservices"));
    }
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Each request has `_btHP` false on the message. An event has none.
#[tokio::test]
async fn requests_carry_bt_hp() {
    let (client, log) = connect().await;
    client.press(HidCommand::Select).await.unwrap();
    client.touch(0.5, 0.5, TouchPhase::Began).await.unwrap();
    client.touch(0.5, 0.5, TouchPhase::Ended).await.unwrap();
    settle(&client).await;
    {
        let l = log.lock().unwrap();
        let messages = &l.seen.messages;
        for m in messages {
            let request = m.kind == Some(MessageType::Request);
            let expected = request.then_some(Value::Bool(false));
            assert_eq!(m.bt_hp, expected, "{m:?}");
        }
        let kind = |id: &str| messages.iter().find(|m| m.id == id).and_then(|m| m.kind);
        assert_eq!(kind("_hidC"), Some(MessageType::Request));
        assert_eq!(kind("_hidT"), Some(MessageType::Event));
        assert_eq!(kind("_interest"), Some(MessageType::Event));
    }
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Each connect takes the next own session id of the process, which is in
/// `_sessionStart` with `_btHP` false.
#[tokio::test]
async fn second_connect_has_larger_session_id() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let mut clients = Vec::new();
    for _ in 0..2 {
        let (client_io, device_io) = tokio::io::duplex(8192);
        spawn_fake(
            &log,
            device_session(device_io, controller.clone(), log.clone()),
        );
        let client = companion::Client::connect_stream(client_io, &creds, &options())
            .await
            .unwrap();
        clients.push(client);
    }
    let ids: Vec<_> = {
        let l = log.lock().unwrap();
        l.seen
            .session_starts
            .iter()
            .map(|c| {
                assert_eq!(c.get("_btHP"), Some(&Value::Bool(false)), "{c:?}");
                c.get("_sid").and_then(Value::as_i64).unwrap()
            })
            .collect()
    };
    assert_eq!(ids.len(), 2);
    assert!(ids[1] > ids[0], "{ids:?}");
    // The tests of this binary run in parallel and take ids from the same
    // counter, so the second id need not be the next one. They make far
    // fewer than 2^16 connects, so a random 32-bit id fails this with high
    // odds.
    assert!(ids[1] < 1 << 16, "{ids:?}");
    for (client, id) in clients.iter().zip(&ids) {
        let ours = client.session_id() & u64::from(u32::MAX);
        assert_eq!(ours, u64::try_from(*id).unwrap());
    }
    for client in &clients {
        client.close().await.unwrap();
    }
    log.assert_closes(2).await;
}

/// `_touchStart` and `_tiStart` are sent only after the `TVRCSessionStart`
/// answer.
#[tokio::test]
async fn touch_and_text_wait_for_tv_remote_answer() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        tv_remote_start: Answer::Held,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let connect = tokio::spawn(async move {
        companion::Client::connect_stream(client_io, &creds, &step_options()).await
    });
    // The clock moves only when all tasks wait, so the device has read all
    // that the client sent.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(labels(&log), START[..QUEUED_AT_ONCE]);
    let released = tokio::time::Instant::now();
    log.lock().unwrap().release(Held::TvRemote);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    // The release ended the wait, not the step limit of 5 s.
    let elapsed = released.elapsed();
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    assert_eq!(labels(&log), START);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An error answer to `TVRCSessionStart` still sends `_touchStart` and
/// `_tiStart`, and the connect works.
#[tokio::test]
async fn tv_remote_error_still_starts_touch_and_text() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        tv_remote_start: Answer::Refuse,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let start = tokio::time::Instant::now();
    let opts = step_options();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    // The error answer ended the wait, not the step limit of 5 s.
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    assert!(client.is_connected());
    assert_eq!(labels(&log), START);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Without a `TVRCSessionStart` answer, the connect returns at the step
/// limit, and `_touchStart` and `_tiStart` are sent then. The device does not
/// answer them either, so the connect must not wait for them.
#[tokio::test]
async fn no_tv_remote_answer_starts_touch_and_text_at_the_limit() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        tv_remote_start: Answer::Silent,
        touch_start: TouchStartAnswer::Silent,
        text_start: Answer::Silent,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let start = tokio::time::Instant::now();
    let opts = step_options();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    // The paused clock moves in steps of 1 ms.
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(5), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(5100), "{elapsed:?}");
    log.wait(|l| l.seen.messages.len() == START.len()).await;
    assert_eq!(labels(&log), START);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Answers to `_touchStart` and `_tiStart` that come after the connect
/// returned are dropped, and the connection stays open.
#[tokio::test]
async fn late_touch_and_text_answers_are_dropped() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        touch_start: TouchStartAnswer::Held,
        text_start_answers: vec![(1, late_text_start())],
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let start = tokio::time::Instant::now();
    let opts = step_options();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    // The connect waits for the held answers until the step limit.
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(5), "{elapsed:?}");
    {
        let mut l = log.lock().unwrap();
        l.release(Held::Touch);
        l.release(Held::Text);
    }
    log.wait(|l| l.held.is_empty() && l.released.is_empty())
        .await;
    // Its answer comes after the late ones.
    client.press(HidCommand::Select).await.unwrap();
    assert!(client.is_connected());
    assert_eq!(labels(&log)[..START.len()], START);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A start request without an answer is no silent timeout. Without a
/// `TVRCSessionStart` answer, `_touchStart` and `_tiStart` are queued at the
/// step limit and time out at once, with no read in between.
#[tokio::test]
async fn start_request_without_answer_is_no_silent_timeout() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        no_attention: true,
        tv_remote_start: Answer::Silent,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut options = step_options();
    options.max_silent_timeouts = 1;
    pause_clock();
    let connect = companion::Client::connect_stream(client_io, &creds, &options);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(client.last_power_state(), AttentionState::Unknown);
    client.press(HidCommand::Select).await.unwrap();
    assert!(client.is_connected());
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// The connect fails when `_sessionStart` or `_systemInfo` fails. After a
/// failed `_sessionStart`, no close message is sent.
#[tokio::test]
async fn failed_required_start_request_fails_connect() {
    for (log, close) in [
        (
            Log {
                session_start: SessionStartAnswer::Error,
                ..Log::default()
            },
            &[][..],
        ),
        (
            Log {
                fail_system_info: true,
                ..Log::default()
            },
            &CLOSE[..],
        ),
    ] {
        let (creds, controller) = pair().await;
        let log = Fake::new(log);
        let (client_io, device_io) = tokio::io::duplex(8192);
        spawn_fake(&log, device_session(device_io, controller, log.clone()));
        let opts = options();
        let connect = companion::Client::connect_stream(client_io, &creds, &opts);
        let err = tokio::time::timeout(WAIT_LIMIT, connect)
            .await
            .unwrap()
            .err()
            .unwrap();
        assert!(
            matches!(
                err,
                Error::Companion(ratv_companion::Error::Device { code: 58_822, .. })
            ),
            "{err}"
        );
        log.assert_closes(1).await;
        assert_eq!(labels(&log), [START.as_slice(), close].concat());
    }
}

/// A pairing identifier that is not valid UTF-8 is sent in `_idsID` as data.
#[tokio::test]
async fn system_info_sends_binary_pairing_id_as_data() {
    const ID: [u8; 3] = [0xFF, 0xFE, 0x01];
    let (creds, mut controller) = pair().await;
    let text = creds.to_secret_string();
    let (keys, _) = text.expose_secret().rsplit_once(':').unwrap();
    let creds: Credentials = format!("{keys}:fffe01").parse().unwrap();
    assert_eq!(creds.client_id(), ID);
    controller.id = ID.to_vec();
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap();
    {
        let l = log.lock().unwrap();
        let id = l.seen.system_infos[0].get("_idsID").unwrap();
        assert_eq!(id.as_bytes(), Some(&ID[..]), "{id:?}");
        assert_eq!(id.as_str(), None);
    }
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An unknown request of the device gets the no-handler answer with its
/// `_x`, also three in a row, in order. The connection stays open.
#[tokio::test]
async fn unknown_device_requests_get_no_handler_answer() {
    let (client, log) = connect().await;
    log.lock()
        .unwrap()
        .device_requests
        .extend([11, 12, 13].map(|xid| DeviceRequest {
            id: "unknownRequest",
            xid: Some(xid),
        }));
    log.wait(|l| l.seen.no_handler_replies.len() == 3).await;
    assert_eq!(log.lock().unwrap().seen.no_handler_replies, [11, 12, 13]);
    client.press(HidCommand::Select).await.unwrap();
    assert!(client.is_connected());
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A request without `_x`, or with an `_x` that does not fit in 32 bits,
/// gets no answer.
#[tokio::test]
async fn device_request_without_valid_xid_gets_no_answer() {
    let (client, log) = connect().await;
    log.lock().unwrap().device_requests.extend([
        DeviceRequest {
            id: "unknownRequest",
            xid: None,
        },
        DeviceRequest {
            id: "unknownRequest",
            xid: Some(1 << 32),
        },
        // Answered after the two above were read.
        DeviceRequest {
            id: "unknownRequest",
            xid: Some(21),
        },
    ]);
    log.wait(|l| !l.seen.no_handler_replies.is_empty()).await;
    settle(&client).await;
    assert_eq!(log.lock().unwrap().seen.no_handler_replies, [21]);
    assert!(client.is_connected());
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A request with an identifier that the library knows only as an event
/// gets the no-handler answer and gives no event.
#[tokio::test]
async fn request_known_only_as_event_gets_no_handler_answer() {
    let (client, log) = connect().await;
    let mut events = client.events();
    let mut now_playing = client.now_playing();
    now_playing.borrow_and_update();
    log.lock().unwrap().device_requests.push(DeviceRequest {
        id: "NowPlayingInfo",
        xid: Some(31),
    });
    log.wait(|l| !l.seen.no_handler_replies.is_empty()).await;
    assert_eq!(log.lock().unwrap().seen.no_handler_replies, [31]);
    // The answer was queued after the request was handled.
    assert!(events.try_recv().is_err());
    assert!(!now_playing.has_changed().unwrap());
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Labels of the close messages of a connection in the status form of
/// media control whose touch and text sessions started.
const CLOSE: [&str; 11] = [
    "TVRCSessionStop",
    "_interest -SupportedActions",
    "_interest -NowPlayingInfo",
    "_interest -SiriStatus",
    "_interest -MediaControlStatus",
    "_interest -_tiStarted",
    "_interest -_tiStopped",
    "_interest -_tiC",
    "_tiStop",
    "_touchStop",
    "_sessionStop",
];

/// [`CLOSE`] without the labels in `left_out`.
fn close_without(left_out: &[&str]) -> Vec<&'static str> {
    CLOSE
        .into_iter()
        .filter(|l| !left_out.contains(l))
        .collect()
}

/// Labels of the fake device from the first `TVRCSessionStop` on: the close
/// messages and what came after them.
fn close_labels(log: &Watched<Log>) -> Vec<String> {
    let labels = labels(log);
    let start = labels
        .iter()
        .position(|l| l == "TVRCSessionStop")
        .unwrap_or(labels.len());
    labels[start..].to_vec()
}

/// Like [`connect_with`], with `opts`.
async fn connect_with_options(log: Log, opts: &ClientOptions) -> (companion::Client, Fake) {
    let (creds, controller) = pair().await;
    let log = Fake::new(log);
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let client = companion::Client::connect_stream(client_io, &creds, opts)
        .await
        .unwrap();
    (client, log)
}

/// `close` sends the close messages of the iPhone remote in its order, then
/// `_sessionStop` with the combined session id, `_btHP` as the integer 0
/// and no `_srvT`, and `_touchStop` with the touch id. Each registration
/// is removed with its own `_interest` event, none for `TVSystemStatus` or
/// `SystemStatus`.
#[tokio::test]
async fn close_messages_follow_iphone_order() {
    let (client, log) = connect().await;
    let session_id = client.session_id();
    client.close().await.unwrap();
    assert_eq!(labels(&log), [START.as_slice(), &CLOSE].concat());
    {
        let l = log.lock().unwrap();
        let stop = &l.seen.session_stops[..];
        let [stop] = stop else {
            panic!("{stop:?}");
        };
        let Value::Dict(fields) = stop else {
            panic!("{stop:?}");
        };
        assert_eq!(fields.len(), 2, "{stop:?}");
        let sid = stop.get("_sid").and_then(Value::as_u64);
        assert_eq!(sid, Some(session_id));
        assert_eq!(stop.get("_btHP"), Some(&Value::Int(0)));
        assert_eq!(l.seen.touch_stops, [Some(Value::Int(TOUCH_ID))]);
        let close = l.seen.messages.iter().skip(START.len());
        for m in close.filter(|m| m.id == "_interest") {
            assert_eq!(m.register, None, "{m:?}");
            assert_eq!(m.deregister.as_ref().map(Vec::len), Some(1), "{m:?}");
        }
    }
    log.assert_closes(1).await;
}

/// Without a touch id, `close` sends no `_touchStop`: the device answered
/// `_touchStart` without `_i`, or did not answer it.
#[tokio::test]
async fn close_without_touch_id_sends_no_touch_stop() {
    for touch_start in [TouchStartAnswer::NoId, TouchStartAnswer::Silent] {
        let (creds, controller) = pair().await;
        let log = Fake::new(Log {
            touch_start,
            ..Log::default()
        });
        let (client_io, device_io) = tokio::io::duplex(8192);
        spawn_fake(&log, device_session(device_io, controller, log.clone()));
        pause_clock();
        let opts = step_options();
        let connect = companion::Client::connect_stream(client_io, &creds, &opts);
        let client = tokio::time::timeout(WAIT_LIMIT, connect)
            .await
            .unwrap()
            .unwrap();
        client.close().await.unwrap();
        assert_eq!(labels(&log)[..START.len()], START, "{touch_start:?}");
        let expected = close_without(&["_touchStop"]);
        assert_eq!(close_labels(&log), expected, "{touch_start:?}");
        assert_eq!(log.lock().unwrap().seen.touch_stops, []);
        log.assert_closes(1).await;
        tokio::time::resume();
    }
}

/// Answers to `_touchStart` and `_tiStart` that come after the connect
/// returned give no touch id and no text session: `close` sends neither
/// `_touchStop` nor `_tiStop`.
#[tokio::test]
async fn late_touch_and_text_answers_give_no_stops() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        tv_remote_start: Answer::Silent,
        touch_start: TouchStartAnswer::Held,
        text_start_answers: vec![(1, late_text_start())],
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let start = tokio::time::Instant::now();
    let opts = step_options();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(5), "{elapsed:?}");
    log.wait(|l| l.held.len() == 2).await;
    {
        let mut l = log.lock().unwrap();
        l.release(Held::Touch);
        l.release(Held::Text);
    }
    log.wait(|l| l.held.is_empty() && l.released.is_empty())
        .await;
    // Its answer comes after the late ones.
    client.press(HidCommand::Select).await.unwrap();
    assert!(!field_kept(&client));
    client.close().await.unwrap();
    assert_eq!(labels(&log)[..START.len()], START);
    assert_eq!(
        close_labels(&log),
        close_without(&["_tiStop", "_touchStop"])
    );
    log.assert_closes(1).await;
}

/// Connects with `connect` as the answer to `_tiStart`, makes a text call
/// with `call` as the answer if it is set, and closes. Returns the result of
/// the text call and [`close_labels`]. The clock is paused, so a `_tiStart`
/// without an answer ends at its limit at once.
async fn close_after_text(
    connect: Answer,
    call: Option<Answer>,
) -> (Option<Result<Option<String>, Error>>, Vec<String>) {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        text_start: connect,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let opts = step_options();
    let client = companion::Client::connect_stream(client_io, &creds, &opts)
        .await
        .unwrap();
    let result = if let Some(call) = call {
        log.lock().unwrap().text_start = call;
        Some(client.text().await)
    } else {
        None
    };
    client.close().await.unwrap();
    log.assert_closes(1).await;
    tokio::time::resume();
    (result, close_labels(&log))
}

/// `close` sends `_tiStop` only when a `_tiStart`, of the connect or of a
/// text call, got an answer without an error in time. The three text
/// registrations are removed in both cases.
#[tokio::test]
async fn close_sends_ti_stop_for_a_started_text_session() {
    let no_ti_stop = close_without(&["_tiStop"]);
    // The connect alone.
    let (_, labels) = close_after_text(Answer::Accept, None).await;
    assert_eq!(labels, CLOSE);
    for connect in [Answer::Refuse, Answer::Silent] {
        let (_, labels) = close_after_text(connect, None).await;
        assert_eq!(labels, no_ti_stop, "{connect:?}");
    }
    // A text call that started the session after a failed connect start.
    for connect in [Answer::Refuse, Answer::Silent] {
        let (result, labels) = close_after_text(connect, Some(Answer::Accept)).await;
        assert_eq!(result.unwrap().unwrap().as_deref(), Some("hel"));
        assert_eq!(labels, CLOSE, "{connect:?}");
    }
    // Only failed starts: an error answer, and no answer in time.
    let (result, labels) = close_after_text(Answer::Refuse, Some(Answer::Refuse)).await;
    let err = result.unwrap().unwrap_err();
    assert!(matches!(err, Error::Companion(_)), "{err}");
    assert_eq!(labels, no_ti_stop);
    let (result, labels) = close_after_text(Answer::Refuse, Some(Answer::Silent)).await;
    let err = result.unwrap().unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_tiStart")), "{err}");
    assert_eq!(labels, no_ti_stop);
}

/// A text call whose `_tiStart` was not sent leaves the text session not
/// started: `close` sends no `_tiStop`, and the device never gets the
/// `_tiStart` of that call.
#[tokio::test]
async fn text_call_not_sent_gives_no_ti_stop() {
    let log = Fake::new(failed_start(vec![]));
    let mut opts = options();
    opts.max_silent_timeouts = 0;
    let (client, log, blocked) = connect_gated_options(log, opts).await;
    pause_clock();
    block_writes(&client, &blocked).await;
    let err = client.text().await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_tiStart")), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    client.close().await.unwrap();
    let labels = labels(&log);
    assert_eq!(labels[..START.len()], START);
    let close = close_without(&["_tiStop"]);
    assert_eq!(labels[START.len()..], [&["silent"][..], &close].concat());
    log.assert_closes(1).await;
}

/// A text call whose future is dropped before its `_tiStart` is answered
/// changes nothing. While the `_tiStart` waits, the text session counts as
/// not started for the close, and the call that waits fails with
/// `Disconnected`. An answer within the limit starts the text session, also
/// with no call that waits.
#[tokio::test]
async fn dropped_text_call_keeps_text_session_state() {
    let held = || TextStart::Held {
        payload: field_payload("two", ""),
        late: false,
    };
    let is_held = |l: &Log| l.held.iter().any(|(_, h, _)| *h == Held::Text);

    // The `_tiStart` of the dropped call still waits at the close.
    let (client, log) = connect_with(failed_start(vec![(2, held())])).await;
    tokio::select! {
        biased;
        () = log.wait(is_held) => {}
        result = client.text() => panic!("text call ended: {result:?}"),
    }
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), close_without(&["_tiStop"]));
    log.assert_closes(1).await;

    // A call waits at the close.
    let (client, log) = connect_with(failed_start(vec![(2, held())])).await;
    let call = tokio::spawn({
        let client = client.clone();
        async move { client.text().await }
    });
    log.wait(is_held).await;
    client.close().await.unwrap();
    let result = tokio::time::timeout(WAIT_LIMIT, call).await.unwrap();
    let err = result.unwrap().unwrap_err();
    assert!(matches!(err, Error::Disconnected), "{err}");
    assert!(!err.is_not_sent());
    assert_eq!(close_labels(&log), close_without(&["_tiStop"]));
    log.assert_closes(1).await;

    // The answer comes in time, after the call was dropped.
    let (client, log) = connect_with(failed_start(vec![(2, held())])).await;
    tokio::select! {
        biased;
        () = log.wait(is_held) => {}
        result = client.text() => panic!("text call ended: {result:?}"),
    }
    assert!(!field_kept(&client));
    log.lock().unwrap().release(Held::Text);
    log.wait(|l| l.held.is_empty() && l.released.is_empty())
        .await;
    settle(&client).await;
    assert!(field_kept(&client));
    // The answer is used: the next call sends no `_tiStart`.
    assert_eq!(client.text().await.unwrap().as_deref(), Some("two"));
    assert_eq!(count(&log, "_tiStart"), 2);
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// An error answer to `TVRCSessionStart` still gives a `TVRCSessionStop`.
#[tokio::test]
async fn close_after_tv_remote_error_sends_tv_remote_stop() {
    let (client, log) = connect_with(Log {
        tv_remote_start: Answer::Refuse,
        ..Log::default()
    })
    .await;
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// Connects with `timeout` and `max_silent_timeouts` 1 to a device that
/// answers no close message, and closes with a paused clock. Returns the
/// time from the call of `close` to the read of `_sessionStop`, and to the
/// return of `close`.
async fn close_without_answers(timeout: Duration) -> (Duration, Duration) {
    let mut opts = options();
    opts.timeout = timeout;
    opts.max_silent_timeouts = 1;
    let (client, log) = connect_with_options(Log::default(), &opts).await;
    log.lock().unwrap().silent_close = true;
    pause_clock();
    let start = tokio::time::Instant::now();
    let close = tokio::spawn({
        let client = client.clone();
        async move { client.close().await }
    });
    log.wait(|l| l.session_stopped).await;
    let stopped = start.elapsed();
    tokio::time::timeout(WAIT_LIMIT, close)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let closed = start.elapsed();
    // The close requests are no silent timeouts.
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(reason.is_none(), "{reason:?}");
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
    tokio::time::resume();
    (stopped, closed)
}

/// A device that answers no close message: `_sessionStop` comes 2 s after
/// the call, and `close` waits for its answer until the timeout of 5 s.
/// The clean close of the fake takes about 100 ms more.
#[tokio::test]
async fn close_without_answers_waits_2_s_then_until_timeout() {
    let (stopped, closed) = close_without_answers(Duration::from_secs(5)).await;
    // The paused clock moves in steps of 1 ms.
    assert!(stopped >= Duration::from_secs(2), "{stopped:?}");
    assert!(stopped < Duration::from_millis(2100), "{stopped:?}");
    assert!(closed >= Duration::from_secs(5), "{closed:?}");
    assert!(closed < Duration::from_millis(5500), "{closed:?}");
}

/// With a timeout under 2 s, `_sessionStop` comes at the timeout, and
/// `close` does not wait for its answer.
#[tokio::test]
async fn close_with_short_timeout_sends_session_stop_at_the_timeout() {
    let (stopped, closed) = close_without_answers(Duration::from_secs(1)).await;
    assert!(stopped >= Duration::from_secs(1), "{stopped:?}");
    assert!(stopped < Duration::from_millis(1100), "{stopped:?}");
    assert!(closed < Duration::from_millis(1500), "{closed:?}");
}

/// The drop of the last clone sends all close messages also when the outbox
/// is full.
#[tokio::test]
async fn drop_with_full_outbox_sends_close_messages() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    drop(client);
    unblock_writes(&blocked);
    log.assert_closes(1).await;
    assert_eq!(close_labels(&log), CLOSE);
}

/// A device that closes the connection when it gets `TVRCSessionStop`:
/// `close` returns `Ok` without a wait for the 2 s.
#[tokio::test]
async fn close_when_device_closes_at_tv_remote_stop() {
    let (client, log) = connect_with(Log {
        close_on_tv_remote_stop: true,
        ..Log::default()
    })
    .await;
    pause_clock();
    let start = tokio::time::Instant::now();
    tokio::time::timeout(WAIT_LIMIT, client.close())
        .await
        .unwrap()
        .unwrap();
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    assert!(!client.is_connected());
    assert_eq!(
        labels(&log).last().map(String::as_str),
        Some("TVRCSessionStop")
    );
    log.no_close_check("the device closes first");
}

/// A device that does not read: `close` returns after the write limit, and
/// not later than the timeout plus the write limit plus 1 s.
#[tokio::test]
async fn close_when_device_does_not_read() {
    let mut opts = options();
    opts.write_timeout = Duration::from_millis(500);
    let (client, log, blocked) = connect_gated_options(Fake::default(), opts).await;
    pause_clock();
    block_writes(&client, &blocked).await;
    let start = tokio::time::Instant::now();
    tokio::time::timeout(WAIT_LIMIT, client.close())
        .await
        .unwrap()
        .unwrap();
    let elapsed = start.elapsed();
    assert!(!client.is_connected());
    // The write that waits started right before `start`, so it ends at its
    // limit of 500 ms.
    assert!(elapsed >= Duration::from_millis(400), "{elapsed:?}");
    // Timeout 100 ms, write limit 500 ms, clean close 1 s.
    assert!(elapsed < Duration::from_millis(1600), "{elapsed:?}");
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::Timeout)),
        "{reason:?}"
    );
    log.assert_closes(1).await;
}

/// Two `close` calls at the same time send one set of close messages, and
/// both return `Ok` after the close. The second call does not cut the wait
/// of the first one: `_sessionStop` still comes after 2 s.
#[tokio::test]
async fn two_close_calls_send_one_set() {
    let mut opts = options();
    opts.timeout = Duration::from_secs(5);
    let (client, log) = connect_with_options(Log::default(), &opts).await;
    log.lock().unwrap().silent_close = true;
    pause_clock();
    let start = tokio::time::Instant::now();
    let close = || {
        let client = client.clone();
        async move {
            let result = client.close().await;
            (result, client.is_connected())
        }
    };
    let stopped = async {
        log.wait(|l| l.session_stopped).await;
        start.elapsed()
    };
    let (first, second, stopped) = tokio::join!(close(), close(), stopped);
    assert!(matches!(first, (Ok(()), false)), "{first:?}");
    assert!(matches!(second, (Ok(()), false)), "{second:?}");
    // The paused clock moves in steps of 1 ms.
    assert!(stopped >= Duration::from_secs(2), "{stopped:?}");
    assert!(stopped < Duration::from_millis(2100), "{stopped:?}");
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// A second `close` while the first one is held without a poll: at its own
/// deadline, the second call queues `_sessionStop` and waits for the close.
#[tokio::test]
async fn second_close_ends_at_its_deadline_when_first_is_held() {
    let mut opts = options();
    opts.timeout = Duration::from_secs(5);
    let (client, log) = connect_with_options(Log::default(), &opts).await;
    log.lock().unwrap().silent_close = true;
    pause_clock();
    let start = tokio::time::Instant::now();
    // Boxed, so that the drop below drops the future.
    let mut first = Box::pin(client.close());
    // Queues the close requests, then waits for their answers.
    assert!(poll_once(first.as_mut()).is_none());
    let second = tokio::time::timeout(WAIT_LIMIT, client.close());
    let stopped = async {
        log.wait(|l| l.session_stopped).await;
        start.elapsed()
    };
    let (second, stopped) = tokio::join!(second, stopped);
    second.unwrap().unwrap();
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(5), "{elapsed:?}");
    // The paused clock moves in steps of 1 ms.
    assert!(stopped >= Duration::from_secs(5), "{stopped:?}");
    assert!(stopped < Duration::from_millis(5100), "{stopped:?}");
    assert!(!client.is_connected());
    assert_eq!(close_labels(&log), CLOSE);
    drop(first);
    log.assert_closes(1).await;
}

/// `close` on a closed connection returns `Ok` at once and sends nothing.
#[tokio::test]
async fn close_on_closed_connection_sends_nothing() {
    let (client, log) = connect().await;
    client.close().await.unwrap();
    let before = labels(&log);
    pause_clock();
    let start = tokio::time::Instant::now();
    client.close().await.unwrap();
    assert_eq!(start.elapsed(), Duration::ZERO);
    assert_eq!(labels(&log), before);
    log.assert_closes(1).await;
}

/// A `close` future that is dropped during the wait for the close requests
/// queues `_sessionStop` at once, and the connection closes.
#[tokio::test]
async fn close_dropped_during_wait_sends_session_stop() {
    let mut opts = options();
    opts.timeout = Duration::from_secs(5);
    let (client, log) = connect_with_options(Log::default(), &opts).await;
    log.lock().unwrap().silent_close = true;
    pause_clock();
    let start = tokio::time::Instant::now();
    tokio::select! {
        () = tokio::time::sleep(Duration::from_secs(1)) => {}
        result = client.close() => panic!("close ended: {result:?}"),
    }
    log.wait(|l| l.session_stopped).await;
    let stopped = start.elapsed();
    assert!(stopped >= Duration::from_secs(1), "{stopped:?}");
    assert!(stopped < Duration::from_millis(1100), "{stopped:?}");
    tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(!client.is_connected());
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// Time of `turn_on` after a sleep that started at `start`.
async fn turn_on_after(client: &companion::Client, start: tokio::time::Instant) -> Duration {
    tokio::time::timeout(WAIT_LIMIT, client.turn_on())
        .await
        .unwrap()
        .unwrap();
    start.elapsed()
}

/// `turn_on` right after `turn_off` waits until the Wake can work.
#[tokio::test(start_paused = true)]
async fn turn_on_waits_after_turn_off() {
    let (client, log) = connect_with(Log::default()).await;
    let start = tokio::time::Instant::now();
    client.turn_off().await.unwrap();
    let took = turn_on_after(&client, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    assert_eq!(log.lock().unwrap().hid.last(), Some(&(13, 2)));
    // Asleep long enough: no wait.
    let start = tokio::time::Instant::now();
    let took = turn_on_after(&client, start).await;
    assert!(took < Duration::from_secs(1), "{took:?}");
    drop(client);
    log.assert_closes(1).await;
}

/// A sleep from another remote, seen as an event, also delays `turn_on`.
#[tokio::test(start_paused = true)]
async fn turn_on_waits_after_asleep_event() {
    let (client, log) = connect_with(Log::default()).await;
    log.lock().unwrap().status_event = Some(1);
    let mut events = client.events();
    // Before the event, so the wait is at least 6 s from here.
    let start = tokio::time::Instant::now();
    settle(&client).await;
    let event = tokio::time::timeout(WAIT_LIMIT, events.recv()).await;
    assert!(matches!(
        event.unwrap().unwrap(),
        Event::SystemStatus(AttentionState::Asleep)
    ));
    let took = turn_on_after(&client, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    assert_eq!(log.lock().unwrap().hid.last(), Some(&(13, 2)));
    drop(client);
    log.assert_closes(1).await;
}

/// A `turn_off` while the device is known to sleep keeps the start of that
/// sleep, so `turn_on` waits only until 6 s after it.
#[tokio::test(start_paused = true)]
async fn turn_off_keeps_known_sleep_start() {
    let (client, log) = connect_with(Log::default()).await;
    log.lock().unwrap().status_event = Some(1);
    let mut events = client.events();
    let start = tokio::time::Instant::now();
    settle(&client).await;
    let event = tokio::time::timeout(WAIT_LIMIT, events.recv()).await;
    assert!(matches!(
        event.unwrap().unwrap(),
        Event::SystemStatus(AttentionState::Asleep)
    ));
    tokio::time::sleep(Duration::from_secs(4)).await;
    client.turn_off().await.unwrap();
    let took = turn_on_after(&client, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    // From the `turn_off`, it would be 10 s.
    assert!(took < Duration::from_secs(7), "{took:?}");
    drop(client);
    log.assert_closes(1).await;
}

/// A `turn_off` right after a `turn_on`, before the awake event, starts a
/// new sleep, so the next `turn_on` waits again.
#[tokio::test(start_paused = true)]
async fn turn_off_after_turn_on_starts_new_sleep() {
    let (client, log) = connect_with(Log::default()).await;
    let start = tokio::time::Instant::now();
    client.turn_off().await.unwrap();
    let took = turn_on_after(&client, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    let start = tokio::time::Instant::now();
    client.turn_off().await.unwrap();
    let took = turn_on_after(&client, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    drop(client);
    log.assert_closes(1).await;
}

/// `turn_on` on a closed connection fails at once, also right after a sleep.
#[tokio::test(start_paused = true)]
async fn turn_on_closed_fails_at_once() {
    let (client, log) = connect_with(Log::default()).await;
    client.turn_off().await.unwrap();
    client.close().await.unwrap();
    let start = tokio::time::Instant::now();
    let err = client.turn_on().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    let took = start.elapsed();
    assert!(took < Duration::from_secs(1), "{took:?}");
    log.assert_closes(1).await;
}

/// Number of Wake presses that the device got.
fn wakes(log: &Watched<Log>) -> usize {
    let log = log.lock().unwrap();
    log.hid.iter().filter(|h| **h == (13, 2)).count()
}

/// Makes the device send the power state `state` and waits for the event.
async fn power_event(client: &companion::Client, log: &Watched<Log>, state: i64) {
    let mut events = client.events();
    log.lock().unwrap().status_event = Some(state);
    settle(client).await;
    let event = tokio::time::timeout(WAIT_LIMIT, async {
        loop {
            if let Event::SystemStatus(state) = events.recv().await.unwrap() {
                break state;
            }
        }
    });
    assert_ne!(event.await.unwrap(), AttentionState::Unknown);
}

/// While the device still reads asleep after the Wake of `turn_on`, Wake is
/// pressed again every 10 s, 3 times.
#[tokio::test(start_paused = true)]
async fn turn_on_presses_wake_again_while_asleep() {
    let (client, log) = connect_with(Log::default()).await;
    power_event(&client, &log, 1).await;
    client.turn_on().await.unwrap();
    assert_eq!(wakes(&log), 1);
    // 9 s, 11 s, 21 s and 31 s after the Wake of `turn_on`.
    for (wait, count) in [(9, 1), (2, 2), (10, 3), (10, 4)] {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        settle(&client).await;
        assert_eq!(wakes(&log), count, "after {wait} s more");
    }
    tokio::time::sleep(Duration::from_secs(40)).await;
    settle(&client).await;
    assert_eq!(wakes(&log), 4);
    drop(client);
    log.assert_closes(1).await;
}

/// An awake event ends the Wake presses of a `turn_on`, also when the device
/// sleeps again right after it.
#[tokio::test(start_paused = true)]
async fn awake_event_ends_wake_again() {
    let (client, log) = connect_with(Log::default()).await;
    power_event(&client, &log, 1).await;
    client.turn_on().await.unwrap();
    power_event(&client, &log, 3).await;
    power_event(&client, &log, 1).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
    settle(&client).await;
    assert_eq!(wakes(&log), 1);
    drop(client);
    log.assert_closes(1).await;
}

/// A `turn_off` ends the Wake presses of an earlier `turn_on`.
#[tokio::test(start_paused = true)]
async fn turn_off_ends_wake_again() {
    let (client, log) = connect_with(Log::default()).await;
    power_event(&client, &log, 1).await;
    client.turn_on().await.unwrap();
    client.turn_off().await.unwrap();
    tokio::time::sleep(Duration::from_secs(40)).await;
    settle(&client).await;
    assert_eq!(wakes(&log), 1);
    drop(client);
    log.assert_closes(1).await;
}

/// A second `turn_on` ends the Wake presses of the first and starts its own.
#[tokio::test(start_paused = true)]
async fn turn_on_again_restarts_wake_again() {
    let (client, log) = connect_with(Log::default()).await;
    power_event(&client, &log, 1).await;
    client.turn_on().await.unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    client.turn_on().await.unwrap();
    // 12 s after the first `turn_on`, 7 s after the second.
    tokio::time::sleep(Duration::from_secs(7)).await;
    settle(&client).await;
    assert_eq!(wakes(&log), 2);
    tokio::time::sleep(Duration::from_secs(60)).await;
    settle(&client).await;
    assert_eq!(wakes(&log), 5);
    drop(client);
    log.assert_closes(1).await;
}

/// An awake and an asleep event during the wait of `turn_on` are older than
/// its Wake, so they do not end the Wake presses.
#[tokio::test(start_paused = true)]
async fn events_during_wait_keep_wake_again() {
    let (client, log) = connect_with(Log::default()).await;
    power_event(&client, &log, 1).await;
    let events = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        power_event(&client, &log, 3).await;
        power_event(&client, &log, 1).await;
    };
    let (result, ()) = tokio::join!(client.turn_on(), events);
    result.unwrap();
    assert_eq!(wakes(&log), 1);
    tokio::time::sleep(Duration::from_secs(11)).await;
    settle(&client).await;
    assert_eq!(wakes(&log), 2);
    drop(client);
    log.assert_closes(1).await;
}

/// The task of the Wake presses holds no client while it waits: the
/// connection closes when the client is dropped.
#[tokio::test(start_paused = true)]
async fn dropped_client_ends_wake_again() {
    let (client, log) = connect_with(Log::default()).await;
    power_event(&client, &log, 1).await;
    client.turn_on().await.unwrap();
    drop(client);
    let start = tokio::time::Instant::now();
    log.assert_closes(1).await;
    let took = start.elapsed();
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert_eq!(wakes(&log), 1);
}

/// A Wake press that the device answers with an error ends the Wake presses.
#[tokio::test(start_paused = true)]
async fn failed_press_ends_wake_again() {
    let (client, log) = connect_with(Log::default()).await;
    power_event(&client, &log, 1).await;
    client.turn_on().await.unwrap();
    log.lock().unwrap().error_keys = vec![(13, 1)];
    tokio::time::sleep(Duration::from_secs(40)).await;
    settle(&client).await;
    assert_eq!(wakes(&log), 2);
    drop(client);
    log.assert_closes(1).await;
}

/// Without an asleep state, `turn_on` presses Wake one time.
#[tokio::test(start_paused = true)]
async fn turn_on_presses_wake_once_when_not_asleep() {
    let (client, log) = connect_with(Log::default()).await;
    client.turn_off().await.unwrap();
    assert_ne!(client.last_power_state(), AttentionState::Asleep);
    client.turn_on().await.unwrap();
    tokio::time::sleep(Duration::from_secs(40)).await;
    settle(&client).await;
    assert_eq!(wakes(&log), 1);
    drop(client);
    log.assert_closes(1).await;
}

/// Time of `AppleTv::turn_on` after a sleep that started at `start`.
#[cfg(feature = "mrp")]
async fn tv_turn_on_after(tv: &ratv::AppleTv, start: tokio::time::Instant) -> Duration {
    tokio::time::timeout(WAIT_LIMIT, tv.turn_on())
        .await
        .unwrap()
        .unwrap();
    start.elapsed()
}

/// A Sleep key press stores the sleep start, so `turn_on` right after it
/// waits until the Wake can work.
#[cfg(feature = "mrp")]
#[tokio::test(start_paused = true)]
async fn turn_on_waits_after_sleep_key() {
    let (tv, log) = apple_tv_with(Log::default()).await;
    let start = tokio::time::Instant::now();
    tv.press(ratv::Key::Sleep).await.unwrap();
    let took = tv_turn_on_after(&tv, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    assert_eq!(log.lock().unwrap().hid.last(), Some(&(13, 2)));
    tv.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A Wake key press 7 s after the sleep start clears it, so the next
/// `turn_off` starts a new sleep and `turn_on` waits again.
#[cfg(feature = "mrp")]
#[tokio::test(start_paused = true)]
async fn wake_key_clears_sleep_start() {
    let (tv, log) = apple_tv_with(Log::default()).await;
    tv.turn_off().await.unwrap();
    tokio::time::sleep(Duration::from_secs(7)).await;
    tv.press(ratv::Key::Wake).await.unwrap();
    let start = tokio::time::Instant::now();
    tv.turn_off().await.unwrap();
    let took = tv_turn_on_after(&tv, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    tv.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A Wake key press less than 6 s after the sleep start can be ignored by
/// the device, so it keeps the start and `turn_on` still waits for it.
#[cfg(feature = "mrp")]
#[tokio::test(start_paused = true)]
async fn early_wake_key_keeps_sleep_start() {
    let (tv, log) = apple_tv_with(Log::default()).await;
    let start = tokio::time::Instant::now();
    tv.turn_off().await.unwrap();
    tv.press(ratv::Key::Wake).await.unwrap();
    let took = tv_turn_on_after(&tv, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    assert!(took < Duration::from_secs(7), "{took:?}");
    tv.close().await.unwrap();
    log.assert_closes(1).await;
}

/// The page, mute and power keys send the codes 15, 16, 18 and 19.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn page_mute_and_power_keys_send_their_codes() {
    use ratv::Key;

    let (tv, log) = apple_tv_with(Log::default()).await;
    for key in [Key::PageUp, Key::PageDown, Key::Mute, Key::Power] {
        tv.press(key).await.unwrap();
    }
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    let hid = [
        (15, 1),
        (15, 2),
        (16, 1),
        (16, 2),
        (18, 1),
        (18, 2),
        (19, 1),
        (19, 2),
    ];
    assert_sent(&log, &hid, &[]);
}

/// The Mute key is sent also when the media control flags of the device
/// lack the volume bit.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn mute_key_is_sent_without_volume_flag() {
    let (tv, log) = apple_tv_with(Log {
        media_flags: Some(0x003),
        ..Log::default()
    })
    .await;
    let flags = tv.companion().unwrap().media_controls().unwrap();
    assert!(!flags.contains(MediaControlFlags::VOLUME), "{flags:?}");
    tv.press(ratv::Key::Mute).await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(18, 1), (18, 2)], &[]);
}

/// Without MRP, `AppleTv::set_volume` sends the Companion media control
/// command 6 in the form of the connection, with the volume limited to 1.0.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_set_volume_uses_companion_status_form() {
    let (tv, log) = apple_tv_with(Log::default()).await;
    tv.set_volume(2.0).await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    // Read from `MessageKeyVolume`.
    assert_eq!(log.lock().unwrap().volume, Some(1.0));
    assert_eq!(count_of(&log, "MediaControlCommand"), 1);
    assert_eq!(count_of(&log, "_mcc"), 0);
}

/// `control_center` presses the power key: code 19 down, then up.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn control_center_presses_power_key() {
    let (tv, log) = apple_tv_with(Log::default()).await;
    tv.control_center().await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(19, 1), (19, 2)], &[]);
}

/// `control_center` with a full outbox fails with `QueueFull`, and the
/// device gets no event of the power key.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn control_center_not_queued_sends_nothing() {
    let (client, log, blocked) = connect_gated().await;
    let tv = ratv::AppleTv::from_clients(Some(client.clone()), None, &options()).unwrap();
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = tv.control_center().await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle_full(&client).await;
    assert_sent(&log, &[], &[]);
    // The next call works.
    tv.control_center().await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(19, 1), (19, 2)], &[]);
}

/// True for the error answer of the fake device to a key event with the
/// `_hBtS` value `state`, see `Log::error_keys`.
const fn is_key_refusal(err: &Error, state: i64) -> bool {
    matches!(
        err,
        Error::Companion(ratv_companion::Error::Device { code, .. }) if *code == -6700 - state
    )
}

/// A press with a full outbox queues neither event.
#[tokio::test]
async fn press_with_full_outbox_sends_nothing() {
    let (client, log, blocked) = connect_gated().await;
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle_full(&client).await;
    assert_eq!(log.lock().unwrap().hid, []);
    // The next press works.
    client.press(HidCommand::Select).await.unwrap();
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A press after `close` fails with `Closed` and queues nothing.
#[tokio::test]
async fn press_after_close_sends_nothing() {
    let (client, log) = connect().await;
    client.close().await.unwrap();
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().hid, []);
}

/// Both events of a press are still in the outbox at the time limit: the
/// press fails with `SendTimeout`, it is no silent timeout, and the device
/// gets no event of the key when it reads again.
#[tokio::test]
async fn press_not_written_is_not_sent() {
    // One silent timeout would close the connection.
    let (client, log, blocked) = connect_gated_with(1).await;
    block_writes(&client, &blocked).await;
    pause_clock();
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle(&client).await;
    assert!(client.is_connected());
    assert_eq!(log.lock().unwrap().hid, []);
    drop(client);
    log.assert_closes(1).await;
}

/// The connection closes on its write limit while both events of a press
/// are still in the outbox: the press fails with `Closed`, and the device
/// gets no event of the key.
#[tokio::test(start_paused = true)]
async fn press_queued_at_write_limit_is_not_sent() {
    let mut opts = options();
    // Shorter than the timeout of 100 ms, so the write ends first.
    opts.write_timeout = Duration::from_millis(50);
    let (client, log, blocked) = connect_gated_options(Fake::default(), opts).await;
    block_writes(&client, &blocked).await;
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::Timeout)),
        "{reason:?}"
    );
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().hid, []);
}

/// The up event of a press does not wait for the answer to the down event.
#[tokio::test]
async fn press_sends_up_before_down_answer() {
    let (client, log) = connect_with(Log {
        held_keys: vec![(6, 1)],
        ..Log::default()
    })
    .await;
    // Boxed, so that its borrow of `client` ends when it is awaited.
    let mut press = Box::pin(client.press(HidCommand::Select));
    tokio::select! {
        biased;
        () = log.wait(|l| l.hid.len() >= 2) => {}
        result = &mut press => panic!("press ended before the down answer: {result:?}"),
    }
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    log.lock().unwrap().release(Held::Key(6, 1));
    tokio::time::timeout(WAIT_LIMIT, press)
        .await
        .unwrap()
        .unwrap();
    drop(client);
    log.assert_closes(1).await;
}

/// Two presses that start before any answer: the device gets down and up
/// of the first one, then down and up of the second one.
#[tokio::test]
async fn two_presses_do_not_mix() {
    let (client, log) = connect().await;
    // `biased` polls in order, and the first poll of a press queues it.
    let both = async {
        tokio::join!(
            biased;
            client.press(HidCommand::Up),
            client.press(HidCommand::Down)
        )
    };
    let (up, down) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    up.unwrap();
    down.unwrap();
    assert_eq!(log.lock().unwrap().hid, [(1, 1), (1, 2), (2, 1), (2, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A press whose future is dropped after its first poll still sends both
/// events.
#[tokio::test]
async fn press_dropped_sends_both_events() {
    let (client, log) = connect().await;
    let mut press = Box::pin(client.press(HidCommand::Select));
    // The first poll queues both events.
    assert!(poll_once(press.as_mut()).is_none());
    drop(press);
    settle(&client).await;
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// The device refuses the down event and answers the up event: the press
/// returns the error of the down event, and the up event was sent.
#[tokio::test]
async fn press_down_refused() {
    let (client, log) = connect_with(Log {
        error_keys: vec![(6, 1)],
        ..Log::default()
    })
    .await;
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(is_key_refusal(&err, 1), "{err}");
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// The device refuses both events: the press returns the error of the down
/// event.
#[tokio::test]
async fn press_both_refused() {
    let (client, log) = connect_with(Log {
        error_keys: vec![(6, 1), (6, 2)],
        ..Log::default()
    })
    .await;
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(is_key_refusal(&err, 1), "{err}");
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// The device refuses the down event and closes the connection when the up
/// event arrives: the press returns the error of the down event.
#[tokio::test]
async fn press_down_refused_then_closed() {
    let (client, log) = connect_with(Log {
        error_keys: vec![(6, 1)],
        close_keys: vec![(6, 2)],
        ..Log::default()
    })
    .await;
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(is_key_refusal(&err, 1), "{err}");
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::Disconnected)),
        "{reason:?}"
    );
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    log.no_close_check("the device closes first");
}

/// A fake device task that panics. Returns after the panic.
async fn panicked_fake() -> Fake {
    let log = Fake::default();
    let task = spawn_fake(&log, async { panic!("planned panic of the fake task") });
    let result = tokio::time::timeout(WAIT_LIMIT, task).await.unwrap();
    assert!(result.unwrap_err().is_panic());
    log
}

/// A panic in a task of the fake device fails the test when its `Fake` is
/// dropped.
#[tokio::test]
#[should_panic(expected = "a task of the fake device panicked")]
async fn fake_task_panic_fails_at_the_drop() {
    drop(panicked_fake().await);
}

/// A panic in a task of the fake device fails `no_close_check`.
#[tokio::test]
#[should_panic(expected = "a task of the fake device panicked")]
async fn fake_task_panic_fails_no_close_check() {
    let log = std::mem::ManuallyDrop::new(panicked_fake().await);
    log.no_close_check("the test checks the panic flag");
}

/// A panic in a task of the fake device fails `assert_closes`, without a
/// wait for a close that does not come.
#[tokio::test(start_paused = true)]
#[should_panic(expected = "a task of the fake device panicked")]
async fn fake_task_panic_fails_assert_closes() {
    let log = std::mem::ManuallyDrop::new(panicked_fake().await);
    log.assert_closes(1).await;
}

/// The device closes the connection when the down event arrives: the press
/// fails with `Disconnected`, because its events left the outbox.
#[tokio::test]
async fn press_closed_by_device() {
    let (client, log) = connect_with(Log {
        close_keys: vec![(6, 1)],
        ..Log::default()
    })
    .await;
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::Disconnected), "{err}");
    assert!(!err.is_not_sent());
    assert_eq!(log.lock().unwrap().hid, [(6, 1)]);
    log.no_close_check("the device closes first");
}

/// The device answers neither event: the press fails with `NoAnswer` after
/// one timeout, and it counts as one silent timeout.
#[tokio::test]
async fn press_without_answers() {
    let log = Log {
        silent_keys: vec![(6, 1), (6, 2)],
        ..Log::default()
    };
    let (client, log) = connect_short(log, 2).await;
    pause_clock();
    let start = tokio::time::Instant::now();
    let err = tokio::time::timeout(WAIT_LIMIT, client.press(HidCommand::Select))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_hidC")), "{err}");
    // One timeout of 100 ms for both answers.
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_millis(100), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(150), "{elapsed:?}");
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    // A wait for a close that must not come. The paused clock moves only
    // when all tasks wait, so the task has handled the timeout when this
    // sleep ends.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(client.is_connected());
    // The press counted: the second silent timeout closes the connection.
    let err = tokio::time::timeout(WAIT_LIMIT, client.request(&Silent))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::NoAnswer("silent")), "{err}");
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    log.assert_closes(1).await;
}

/// The device does not answer the down event and refuses the up event: the
/// press fails with `NoAnswer` at the time limit.
#[tokio::test]
async fn press_down_not_answered_up_refused() {
    let log = Log {
        silent_keys: vec![(6, 1)],
        error_keys: vec![(6, 2)],
        ..Log::default()
    };
    let (client, log) = connect_short(log, 2).await;
    pause_clock();
    let start = tokio::time::Instant::now();
    let err = tokio::time::timeout(WAIT_LIMIT, client.press(HidCommand::Select))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_hidC")), "{err}");
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_millis(100), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(150), "{elapsed:?}");
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// The device answers the down event and refuses the up event: the press
/// returns the error of the up event.
#[tokio::test]
async fn press_up_refused() {
    let (client, log) = connect_with(Log {
        error_keys: vec![(6, 2)],
        ..Log::default()
    })
    .await;
    let err = client.press(HidCommand::Select).await.unwrap_err();
    assert!(is_key_refusal(&err, 2), "{err}");
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// The device answers the down event late and never answers the up event:
/// the press fails with `NoAnswer` when the timeout has passed since the
/// call, not since the down answer.
#[tokio::test]
async fn press_up_not_answered() {
    let log = Log {
        held_keys: vec![(6, 1)],
        silent_keys: vec![(6, 2)],
        ..Log::default()
    };
    let (client, log) = connect_short(log, 1).await;
    pause_clock();
    let start = tokio::time::Instant::now();
    let answer_down = async {
        tokio::time::sleep(Duration::from_millis(60)).await;
        log.lock().unwrap().release(Held::Key(6, 1));
    };
    let both = async { tokio::join!(client.press(HidCommand::Select), answer_down) };
    let (result, ()) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    let err = result.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_hidC")), "{err}");
    // 100 ms from the call. From the down answer, it would be 160 ms.
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_millis(100), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(150), "{elapsed:?}");
    assert_eq!(log.lock().unwrap().hid, [(6, 1), (6, 2)]);
    // The down answer was read, so this is no silent timeout: one would
    // close the connection. The paused clock moves only when all tasks
    // wait, so the task has handled the timeout when this sleep ends.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(client.is_connected());
    drop(client);
    log.assert_closes(1).await;
}

/// The device does not answer the screensaver button, so `press` only
/// queues its down and up events. It neither waits nor counts as a silent
/// timeout, so the connection stays open.
#[tokio::test]
async fn screensaver_press_does_not_wait() {
    // One silent timeout would close the connection.
    let (client, log) = connect_short(Log::default(), 1).await;
    pause_clock();
    let short = Duration::from_millis(50);
    // Own limit: shorter than the request timeout of 100 ms. A press that
    // waits for the answers that never come would end it.
    let sent = tokio::time::timeout(short, client.press(HidCommand::Screensaver)).await;
    sent.unwrap().unwrap();
    log.wait(|l| l.hid.len() >= 2).await;
    assert_eq!(log.lock().unwrap().hid, [(11, 1), (11, 2)]);
    // A wait for a close that must not come, past the request timeout.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(client.is_connected());
    drop(client);
    log.assert_closes(1).await;
}

/// A Menu press while Siri is held sends `_siriStop` before the Menu key.
#[tokio::test]
async fn menu_press_sends_siri_stop_first() {
    let (client, log) = connect().await;
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    client.press(HidCommand::Menu).await.unwrap();
    assert!(siri.ended());
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "stop", "menu"]
    );
    assert_eq!(log.lock().unwrap().hid[2..], [(5, 1), (5, 2)]);
    drop((siri, client));
    log.assert_closes(1).await;
}

/// A Sleep press stores the sleep start, so `turn_on` right after it waits
/// until the Wake can work.
#[tokio::test(start_paused = true)]
async fn turn_on_waits_after_sleep_press() {
    let (client, log) = connect_with(Log::default()).await;
    let start = tokio::time::Instant::now();
    client.press(HidCommand::Sleep).await.unwrap();
    let took = turn_on_after(&client, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    assert_eq!(
        log.lock().unwrap().hid,
        [(12, 1), (12, 2), (13, 1), (13, 2)]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A Sleep press that the device refuses stores no sleep start, so
/// `turn_on` presses Wake at once.
#[tokio::test(start_paused = true)]
async fn refused_sleep_press_stores_no_sleep_start() {
    let (client, log) = connect_with(Log {
        error_keys: vec![(12, 2)],
        ..Log::default()
    })
    .await;
    let err = client.press(HidCommand::Sleep).await.unwrap_err();
    assert!(is_key_refusal(&err, 2), "{err}");
    let start = tokio::time::Instant::now();
    let took = turn_on_after(&client, start).await;
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert_eq!(
        log.lock().unwrap().hid,
        [(12, 1), (12, 2), (13, 1), (13, 2)]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A click is one `_hidC` message with `_hBtS` 0, and nothing else.
#[tokio::test]
async fn click_is_one_message() {
    let (client, log) = connect().await;
    client.click(HidCommand::Home).await.unwrap();
    settle(&client).await;
    assert_eq!(log.lock().unwrap().hid, [(7, 0)]);
    drop(client);
    log.assert_closes(1).await;
}

/// The device refuses a click: the click returns that error and sends no
/// release.
#[tokio::test]
async fn click_refused_sends_no_release() {
    let (client, log) = connect_with(Log {
        error_keys: vec![(6, 0)],
        ..Log::default()
    })
    .await;
    let err = client.click(HidCommand::Select).await.unwrap_err();
    assert!(is_key_refusal(&err, 0), "{err}");
    settle(&client).await;
    assert_eq!(log.lock().unwrap().hid, [(6, 0)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A click whose future is dropped before the answer sends no release.
#[tokio::test]
async fn click_dropped_sends_no_release() {
    let (client, log) = connect_with(Log {
        held_keys: vec![(6, 0)],
        ..Log::default()
    })
    .await;
    // Boxed, so that its borrow of `client` ends when it is dropped.
    let mut click = Box::pin(client.click(HidCommand::Select));
    tokio::select! {
        biased;
        () = log.wait(|l| !l.hid.is_empty()) => {}
        result = &mut click => panic!("click ended before its answer: {result:?}"),
    }
    drop(click);
    log.lock().unwrap().release(Held::Key(6, 0));
    settle(&client).await;
    assert_eq!(log.lock().unwrap().hid, [(6, 0)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A click with a full outbox fails with `QueueFull` and sends nothing.
#[tokio::test]
async fn click_with_full_outbox_sends_nothing() {
    let (client, log, blocked) = connect_gated().await;
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = client.click(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle_full(&client).await;
    assert_eq!(log.lock().unwrap().hid, []);
    // The next click works.
    client.click(HidCommand::Select).await.unwrap();
    assert_eq!(log.lock().unwrap().hid, [(6, 0)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A click that the device does not answer fails with `NoAnswer` and counts
/// as a silent timeout: with `max_silent_timeouts` 1 the connection closes.
#[tokio::test]
async fn click_without_answer_closes() {
    let log = Log {
        silent_keys: vec![(6, 0)],
        ..Log::default()
    };
    let (client, log) = connect_short(log, 1).await;
    pause_clock();
    let err = tokio::time::timeout(WAIT_LIMIT, client.click(HidCommand::Select))
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_hidC")), "{err}");
    assert!(!err.is_not_sent());
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    assert_eq!(log.lock().unwrap().hid, [(6, 0)]);
    log.assert_closes(1).await;
}

/// A click after `close` fails with `Closed` and sends nothing.
#[tokio::test]
async fn click_after_close_sends_nothing() {
    let (client, log) = connect().await;
    client.close().await.unwrap();
    let err = client.click(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().hid, []);
}

/// Two clicks that are queued one after the other, before the first answer:
/// the device gets them in that order.
#[tokio::test]
async fn two_clicks_keep_their_order() {
    let (client, log) = connect_with(Log {
        held_keys: vec![(1, 0)],
        ..Log::default()
    })
    .await;
    // `biased` polls in order, and the first poll of a click queues it.
    // Boxed, so that its borrow of `client` ends when it is awaited.
    let mut both = Box::pin(async {
        tokio::join!(
            biased;
            client.click(HidCommand::Up),
            client.click(HidCommand::Down)
        )
    });
    tokio::select! {
        biased;
        () = log.wait(|l| l.hid.len() >= 2) => {}
        result = &mut both => panic!("clicks ended before the first answer: {result:?}"),
    }
    assert_eq!(log.lock().unwrap().hid, [(1, 0), (2, 0)]);
    log.lock().unwrap().release(Held::Key(1, 0));
    let (up, down) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    up.unwrap();
    down.unwrap();
    assert_eq!(log.lock().unwrap().hid, [(1, 0), (2, 0)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A click that is still in the outbox at the time limit fails with
/// `SendTimeout`, it is no silent timeout, and the device gets no `_hidC`
/// when it reads again.
#[tokio::test]
async fn click_not_written_is_not_sent() {
    // One silent timeout would close the connection.
    let (client, log, blocked) = connect_gated_with(1).await;
    block_writes(&client, &blocked).await;
    pause_clock();
    let err = client.click(HidCommand::Select).await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle(&client).await;
    assert!(client.is_connected());
    assert_eq!(log.lock().unwrap().hid, []);
    drop(client);
    log.assert_closes(1).await;
}

/// The device does not answer the screensaver button, so `click` only
/// queues its message. It neither waits nor counts as a silent timeout, so
/// the connection stays open.
#[tokio::test]
async fn screensaver_click_does_not_wait() {
    // One silent timeout would close the connection.
    let (client, log) = connect_short(Log::default(), 1).await;
    pause_clock();
    let short = Duration::from_millis(50);
    // Own limit: shorter than the request timeout of 100 ms. A click that
    // waits for the answer that never comes would end it.
    let sent = tokio::time::timeout(short, client.click(HidCommand::Screensaver)).await;
    sent.unwrap().unwrap();
    log.wait(|l| !l.hid.is_empty()).await;
    // A wait for a close that must not come, past the request timeout.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(client.is_connected());
    assert_eq!(log.lock().unwrap().hid, [(11, 0)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A Menu click while Siri is held sends `_siriStop` before the click.
#[tokio::test]
async fn menu_click_sends_siri_stop_first() {
    let (client, log) = connect().await;
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    client.click(HidCommand::Menu).await.unwrap();
    assert!(siri.ended());
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "stop", "menu click"]
    );
    assert_eq!(log.lock().unwrap().hid[2..], [(5, 0)]);
    drop((siri, client));
    log.assert_closes(1).await;
}

/// A Menu click that does not fit in the outbox still ends the Siri
/// session: `_siriStop` skips the outbox size limit, and no Menu click is
/// sent.
#[tokio::test]
async fn menu_click_not_queued_still_ends_siri() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // The answer to `_siriStart` comes before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = client.click(HidCommand::Menu).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(siri.ended());
    unblock_writes(&blocked);
    // Not `settle`: its request does not fit while the outbox is full.
    log.wait(|l| l.siri.len() >= 4).await;
    settle_full(&client).await;
    siri.finish().await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "stop", "up"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A Menu click without a Siri session sends no `_siriStop`.
#[tokio::test]
async fn menu_click_without_siri_sends_no_stop() {
    let (client, log) = connect().await;
    client.click(HidCommand::Menu).await.unwrap();
    settle(&client).await;
    assert_eq!(log.lock().unwrap().siri, ["menu click"]);
    assert_eq!(log.lock().unwrap().hid, [(5, 0)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A Sleep click stores the sleep start, so `turn_on` right after it waits
/// until the Wake can work, as after a Sleep press.
#[tokio::test(start_paused = true)]
async fn turn_on_waits_after_sleep_click() {
    let (client, log) = connect_with(Log::default()).await;
    let start = tokio::time::Instant::now();
    client.click(HidCommand::Sleep).await.unwrap();
    let took = turn_on_after(&client, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    assert_eq!(log.lock().unwrap().hid, [(12, 0), (13, 1), (13, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// A Wake click 7 s after the sleep start clears it, so the next
/// `turn_off` starts a new sleep and `turn_on` waits again.
#[tokio::test(start_paused = true)]
async fn wake_click_clears_sleep_start() {
    let (client, log) = connect_with(Log::default()).await;
    client.turn_off().await.unwrap();
    tokio::time::sleep(Duration::from_secs(7)).await;
    client.click(HidCommand::Wake).await.unwrap();
    let start = tokio::time::Instant::now();
    client.turn_off().await.unwrap();
    let took = turn_on_after(&client, start).await;
    assert!(took >= Duration::from_secs(6), "{took:?}");
    assert_eq!(
        log.lock().unwrap().hid,
        [
            (12, 1),
            (12, 2),
            (13, 0),
            (12, 1),
            (12, 2),
            (13, 1),
            (13, 2)
        ]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A Sleep click that the device refuses stores no sleep start, so
/// `turn_on` presses Wake at once.
#[tokio::test(start_paused = true)]
async fn refused_sleep_click_stores_no_sleep_start() {
    let (client, log) = connect_with(Log {
        error_keys: vec![(12, 0)],
        ..Log::default()
    })
    .await;
    let err = client.click(HidCommand::Sleep).await.unwrap_err();
    assert!(is_key_refusal(&err, 0), "{err}");
    let start = tokio::time::Instant::now();
    let took = turn_on_after(&client, start).await;
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert_eq!(log.lock().unwrap().hid, [(12, 0), (13, 1), (13, 2)]);
    drop(client);
    log.assert_closes(1).await;
}

/// `AppleTv::click` of a key without a Companion code needs MRP: a handle
/// with only Companion fails with `NotConnected(Mrp)` and sends nothing.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn click_of_mrp_only_key_without_mrp() {
    use ratv::{Key, Protocol};

    let (tv, log) = apple_tv_with(Log::default()).await;
    let err = tv.click(Key::TopMenu).await.unwrap_err();
    assert!(matches!(err, Error::NotConnected(Protocol::Mrp)), "{err}");
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[], &[]);
}

/// Limit of the allocations of one `press` call after the first one.
const PRESS_ALLOCATIONS: u64 = 8;

/// A `press` after the first one allocates no more than
/// [`PRESS_ALLOCATIONS`]. The counter is per thread, so the fake device
/// runs on its own thread and its allocations do not count.
#[test]
fn press_allocations() {
    use allocation_counter::measure;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    let rt = runtime();
    let (creds, controller) = rt.block_on(pair());
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    let device_log = log.clone();
    let device = std::thread::spawn(move || {
        runtime().block_on(device_session(device_io, controller, device_log));
    });
    let client = rt
        .block_on(companion::Client::connect_stream(
            client_io,
            &creds,
            &options(),
        ))
        .unwrap();
    // The first call sizes the buffers.
    rt.block_on(client.press(HidCommand::Menu)).unwrap();
    assert_eq!(log.lock().unwrap().hid, [(5, 1), (5, 2)]);
    let keys = [
        (HidCommand::Up, 1),
        (HidCommand::Down, 2),
        (HidCommand::Left, 3),
        (HidCommand::Right, 4),
        (HidCommand::Select, 6),
    ];
    for (presses, (key, code)) in (2..).zip(keys) {
        let info = measure(|| rt.block_on(client.press(key)).unwrap());
        // The device got the down and the up event of this key.
        let hid = log.lock().unwrap().hid.clone();
        assert_eq!(hid.len(), 2 * presses, "{hid:?}");
        assert_eq!(hid[hid.len() - 2..], [(code, 1), (code, 2)]);
        assert!(
            info.count_total <= PRESS_ALLOCATIONS,
            "press of {key:?} allocated {info:?}"
        );
    }
    drop(client);
    rt.block_on(log.assert_closes(1));
    device.join().unwrap();
}

/// Waits until the device has read all messages that were sent before.
async fn settle(client: &companion::Client) {
    client.volume().await.unwrap();
}

#[tokio::test]
async fn siri() {
    let (client, log) = connect().await;
    let options = companion::SiriOptions::default();
    let mut siri = client.start_siri(&options).await.unwrap();
    assert!(matches!(
        client.start_siri(&options).await,
        Err(Error::SiriActive)
    ));
    let start = Instant::now();
    for size in 1..=12 {
        siri.send(&b"Voice bytes!"[..size]).await.unwrap();
    }
    let shared: &companion::Siri = &siri;
    assert!(!shared.ended());
    // Counts and flags, no audio.
    assert_eq!(
        format!("{siri:?}"),
        "Siri { packets: 10, kept: 2, held: true, ended: false, ptt_flags: false, .. }"
    );
    siri.finish().await.unwrap();
    // Events of 100 ms, no faster than real time: the third is sent after 200 ms.
    assert!(start.elapsed() >= Duration::from_millis(200));
    // Dropping releases Siri too.
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    drop(client);
    log.assert_closes(1).await;

    let log = log.lock().unwrap();
    assert_eq!(
        log.siri,
        [
            "click",
            "down",
            "start",
            "1+2+3+4+5",
            "6+7+8+9+10",
            "11+12",
            "up",
            "stop",
            "click",
            "down",
            "start",
            "up",
            "stop"
        ]
    );
    assert_eq!(
        log.hid,
        [(10, 0), (10, 1), (10, 2), (10, 0), (10, 1), (10, 2)]
    );
    assert_eq!(log.siri_ptt, [None; 4]);
    // Without `set_gain`, the level of packets from `send` is 1.0.
    assert_eq!(log.siri_levels, [1.0; 3]);
}

#[tokio::test]
async fn state_read_when_connecting() {
    let (client, log) = connect().await;
    assert_eq!(client.siri_enabled(), Some(true));
    assert_eq!(client.guide_supported(), Some(true));
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
    drop(client);
    log.assert_closes(1).await;
}

/// A refresh asks for the media control flags again, in the form of the
/// connection, and fetches now playing. Both answers replace the stored
/// values. The receivers get one `Event::MediaControl`.
#[tokio::test]
async fn refresh_reads_state_again() {
    for form in [MediaForm::Status, MediaForm::Legacy] {
        refresh_reads_state_again_in(form).await;
    }
}

async fn refresh_reads_state_again_in(form: MediaForm) {
    let (client, log) = connect_in(form).await;
    assert!(client.refresh_checks_connection());
    let mut events = client.events();
    wait_for_flags(&client, &mut events).await;
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
    assert_eq!(
        client.now_playing().borrow().state,
        Some(companion::PlaybackState::Playing)
    );
    {
        let mut l = log.lock().unwrap();
        l.media_flags = Some(0x603);
        l.paused = true;
    }
    client.refresh().await.unwrap();
    // Both answers came before the reply to the fetch.
    assert_eq!(
        client.now_playing().borrow().state,
        Some(companion::PlaybackState::Paused)
    );
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x603)));
    assert_eq!(
        events.try_recv().unwrap(),
        Event::MediaControl(MediaControlFlags(0x603))
    );
    assert!(events.try_recv().is_err(), "{form:?}");
    assert_eq!(log.lock().unwrap().now_playing_fetches, 2);
    // The flags request of the form and nothing of the other form, then
    // the fetch.
    let labels = labels(&log);
    let sent = &labels[labels.len() - 2..];
    let (flags, interests, fetches) = match form {
        MediaForm::Status => ("FetchMediaControlStatus", 9, 2),
        MediaForm::Legacy => ("_interest +_iMC", 11, 1),
    };
    assert_eq!(sent, [flags, "FetchCurrentNowPlayingInfoEvent"], "{form:?}");
    {
        let l = log.lock().unwrap();
        assert_eq!(l.interests, interests, "{form:?}");
        assert_eq!(l.seen.media_fetches.len(), fetches, "{form:?}");
    }
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An answer without a now playing event keeps the value.
#[tokio::test]
async fn refresh_answer_without_event_keeps_value() {
    let (client, log) = connect().await;
    assert_eq!(
        client.now_playing().borrow().state,
        Some(companion::PlaybackState::Playing)
    );
    {
        let mut l = log.lock().unwrap();
        l.silent_now_playing = true;
        // An event would now say paused.
        l.paused = true;
    }
    client.refresh().await.unwrap();
    {
        let l = log.lock().unwrap();
        assert_eq!(l.now_playing_fetches, 2);
        assert_eq!(l.seen.media_fetches.len(), 2);
    }
    assert_eq!(
        client.now_playing().borrow().state,
        Some(companion::PlaybackState::Playing)
    );
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An error answer to the now playing fetch counts as success. A closed
/// connection fails.
#[tokio::test]
async fn refresh_error_answer_and_closed() {
    let (client, log) = connect().await;
    assert_eq!(
        client.now_playing().borrow().state,
        Some(companion::PlaybackState::Playing)
    );
    {
        let mut l = log.lock().unwrap();
        l.fail_now_playing = true;
        // A normal answer would now say paused.
        l.paused = true;
    }
    client.refresh().await.unwrap();
    {
        let l = log.lock().unwrap();
        assert_eq!(l.now_playing_fetches, 2);
        assert_eq!(l.seen.media_fetches.len(), 2);
    }
    assert_eq!(
        client.now_playing().borrow().state,
        Some(companion::PlaybackState::Playing)
    );
    client.close().await.unwrap();
    let err = client.refresh().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
}

/// A fetch without an answer fails with `NoAnswer`, not `Ok`.
#[tokio::test]
async fn refresh_no_answer_fails() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut options = options();
    options.connect_timeout = Some(WAIT_LIMIT);
    // Short, so the fetch without an answer ends soon.
    options.timeout = Duration::from_millis(300);
    let client = companion::Client::connect_stream(client_io, &creds, &options)
        .await
        .unwrap();
    log.lock().unwrap().no_now_playing = true;
    let err = client.refresh().await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer(_)), "{err}");
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Connects to a fake device that does not answer the now playing fetch.
/// `timeout` is the limit of each request after the connect.
async fn connect_no_now_playing(mut log: Log, timeout: Duration) -> (companion::Client, Fake) {
    let (creds, controller) = pair().await;
    log.no_now_playing = true;
    let log = Fake::new(log);
    let addr = listen(controller, log.clone()).await;
    let mut options = no_now_playing_options();
    options.timeout = timeout;
    let client = companion::Client::connect(addr, &creds, &options)
        .await
        .unwrap();
    (client, log)
}

/// When the now playing fetch of the connect got no answer, a refresh asks
/// for the power state and not for now playing. An error answer counts as
/// success. No answer fails with `NoAnswer`.
#[tokio::test]
async fn refresh_asks_power_state_without_now_playing_answer() {
    // Short, so the last refresh ends soon.
    let (client, log) = connect_no_now_playing(Log::default(), Duration::from_secs(1)).await;
    assert!(client.refresh_checks_connection());
    {
        let mut l = log.lock().unwrap();
        assert_eq!((l.now_playing_fetches, l.attention_fetches), (1, 1));
        l.media_flags = Some(0x603);
    }
    client.refresh().await.unwrap();
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x603)));
    assert_eq!(client.now_playing().borrow().title, None);
    {
        let mut l = log.lock().unwrap();
        assert_eq!((l.now_playing_fetches, l.attention_fetches), (1, 2));
        assert_eq!(l.seen.media_fetches.len(), 2);
        l.fail_attention = true;
    }
    client.refresh().await.unwrap();
    {
        let mut l = log.lock().unwrap();
        assert_eq!((l.now_playing_fetches, l.attention_fetches), (1, 3));
        l.no_attention = true;
    }
    let err = client.refresh().await.unwrap_err();
    assert!(
        matches!(err, Error::NoAnswer("FetchAttentionState")),
        "{err}"
    );
    {
        let l = log.lock().unwrap();
        assert_eq!((l.now_playing_fetches, l.attention_fetches), (1, 4));
    }
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// The power state answer of a refresh sets the last power state when the
/// answer of the connect was unknown.
#[tokio::test]
async fn refresh_power_answer_sets_last_power_state() {
    let log = Log {
        attention_once: Some(0),
        attention: Some(2),
        ..Log::default()
    };
    let (client, log) = connect_no_now_playing(log, WAIT_LIMIT).await;
    assert!(client.refresh_checks_connection());
    assert_eq!(client.last_power_state(), AttentionState::Unknown);
    client.refresh().await.unwrap();
    assert_eq!(client.last_power_state(), AttentionState::Screensaver);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// When both fetches of the connect got no answer, a refresh only asks for
/// the media control flags, here in the status form.
#[tokio::test]
async fn refresh_without_fetch_answers_only_asks_for_flags() {
    let log = Log {
        no_attention: true,
        ..Log::default()
    };
    let (client, log) = connect_no_now_playing(log, WAIT_LIMIT).await;
    assert!(!client.refresh_checks_connection());
    log.lock().unwrap().media_flags = Some(0x603);
    let mut events = client.events();
    client.refresh().await.unwrap();
    // The refresh waits for no answer, so wait for the flags.
    let event = tokio::time::timeout(WAIT_LIMIT, events.recv()).await;
    assert_eq!(
        event.unwrap().unwrap(),
        Event::MediaControl(MediaControlFlags(0x603))
    );
    {
        let l = log.lock().unwrap();
        assert_eq!((l.now_playing_fetches, l.attention_fetches), (1, 1));
        assert_eq!(l.interests, 9);
        assert_eq!(l.seen.media_fetches.len(), 2);
        let last = l.seen.messages.last().map(|m| m.id.as_str());
        assert_eq!(last, Some("FetchMediaControlStatus"));
    }
    client.close().await.unwrap();
    let err = client.refresh().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
}

/// Connects to a fake device with `log` on a paused clock, with a connect
/// step limit of 5 s and `max_silent_timeouts`. Returns the time that the
/// connect took as well.
async fn connect_with_step_limit(
    log: Log,
    max_silent_timeouts: u32,
) -> (companion::Client, Fake, Duration) {
    let (creds, controller) = pair().await;
    let log = Fake::new(log);
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut opts = step_options();
    opts.max_silent_timeouts = max_silent_timeouts;
    pause_clock();
    let start = tokio::time::Instant::now();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    (client, log, start.elapsed())
}

/// A media control flags event of the device.
const fn media_event(form: MediaForm, flags: Option<i64>) -> MediaEvent {
    MediaEvent { form, flags }
}

/// Makes the device send `events`, and waits until the client has read
/// them.
async fn device_sends_media(client: &companion::Client, log: &Watched<Log>, events: &[MediaEvent]) {
    log.lock().unwrap().media_events = events.to_vec();
    log.wait(|l| l.media_events.is_empty()).await;
    // Its answer comes after the events.
    settle(client).await;
}

/// The next event of `events`, which must be there.
fn next_event(events: &mut tokio::sync::broadcast::Receiver<Event>) -> Event {
    events.try_recv().unwrap()
}

/// Fails unless `events` has no event that waits.
fn assert_no_event(events: &mut tokio::sync::broadcast::Receiver<Event>) {
    let next = events.try_recv();
    assert!(
        matches!(
            next,
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
        ),
        "{next:?}"
    );
}

/// Whether an `_interest` event that the device got names `name`, in
/// `_regEvents` or in `_deregEvents`.
fn interest_names(log: &Watched<Log>, name: &str) -> bool {
    let log = log.lock().unwrap();
    let has = |names: &Option<Vec<String>>| names.iter().flatten().any(|n| n == name);
    let mut messages = log.seen.messages.iter();
    messages.any(|m| has(&m.register) || has(&m.deregister))
}

/// [`CLOSE`] of a connection in the legacy form: with the `_iMC` removal
/// right after the one for `MediaControlStatus`.
fn legacy_close() -> Vec<&'static str> {
    let mut close = CLOSE.to_vec();
    let status = "_interest -MediaControlStatus";
    let at = close.iter().position(|l| *l == status).unwrap();
    close.insert(at + 1, "_interest -_iMC");
    close
}

/// A device that answers the `FetchMediaControlStatus` of the connect
/// without an error gives the status form: the flags of the answer are
/// there when the connect returns, a command goes as `MediaControlCommand`,
/// and no `_interest` event names `_iMC`, also not at the close. The flags
/// stay after the close.
#[tokio::test]
async fn answered_fetch_gives_the_status_form() {
    let (client, log) = connect().await;
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
    // The fetch comes right after its registration, and both after
    // `TVRCSessionStart` and before the registration of `SiriStatus`.
    assert_eq!(labels(&log), START);
    assert_eq!(
        START[2..6],
        [
            "TVRCSessionStart",
            "_interest +MediaControlStatus",
            "FetchMediaControlStatus",
            "_interest +SiriStatus"
        ]
    );
    assert_eq!(log.lock().unwrap().seen.media_fetches, [4]);
    client.media(companion::MediaControl::Play).await.unwrap();
    assert_eq!(media_commands(&log), [(1, MediaForm::Status)]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(count_of(&log, "_mcc"), 0);
    assert!(!interest_names(&log, "_iMC"));
    assert_eq!(close_labels(&log), CLOSE);
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
}

/// An error answer to the `FetchMediaControlStatus` of the connect, the
/// error of a missing handler or another one, gives the legacy form: ten
/// registrations, one of them `_iMC`, queued after the messages that the
/// connect queues at once. The flags come from the `_iMC` event, and a
/// command goes as `_mcc`.
#[tokio::test]
async fn fetch_error_gives_the_legacy_form() {
    for fetch in [MediaFetch::Refuse, MediaFetch::Error] {
        let (client, log) = connect_with(Log {
            media_fetch: fetch,
            ..Log::default()
        })
        .await;
        let mut events = client.events();
        wait_for_flags(&client, &mut events).await;
        assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
        client
            .media(companion::MediaControl::NextTrack)
            .await
            .unwrap();
        assert_eq!(media_commands(&log), [(3, MediaForm::Legacy)], "{fetch:?}");
        assert_eq!(count_of(&log, "MediaControlCommand"), 0, "{fetch:?}");
        {
            let l = log.lock().unwrap();
            assert_eq!(l.seen.media_fetches, [4], "{fetch:?}");
            let messages = l.seen.messages.iter().enumerate();
            let interests: Vec<_> = messages.filter(|(_, m)| m.id == "_interest").collect();
            assert_eq!(interests.len(), 10, "{fetch:?}");
            let mut legacy = Vec::new();
            for (at, m) in interests {
                let names = m.register.as_deref().unwrap();
                assert_eq!(names.len(), 1, "{m:?}");
                assert_ne!(names[0], "_siriEndpoint");
                assert_eq!(m.deregister, None, "{m:?}");
                if names[0] == "_iMC" {
                    legacy.push(at);
                }
            }
            // One registration of `_iMC`, sent after the device answered
            // the fetch: it is not one of the messages queued at once.
            let [at] = legacy[..] else {
                panic!("{legacy:?}");
            };
            assert!(at >= QUEUED_AT_ONCE, "{fetch:?}: {at}");
        }
        client.close().await.unwrap();
        log.assert_closes(1).await;
    }
}

/// The `_iMC` registration of the legacy form is sent when the error answer
/// to the fetch comes, not at the end of the connect: the device gets it
/// while it still holds the answer to `TVRCSessionStart`. A drop of the
/// connect future then removes `MediaControlStatus` and `_iMC`.
#[tokio::test]
async fn legacy_registration_follows_the_error_answer() {
    let (connect, log) = waiting_connect(Log {
        media_fetch: MediaFetch::Refuse,
        tv_remote_start: Answer::Held,
        ..Log::default()
    })
    .await;
    let start = [&START[..QUEUED_AT_ONCE], &["_interest +_iMC"]].concat();
    assert_eq!(labels(&log), start);
    {
        let l = log.lock().unwrap();
        let interests = l.seen.messages.iter().filter(|m| m.id == "_interest");
        let names: Vec<_> = interests.map(|m| m.register.clone().unwrap()).collect();
        assert_eq!(names.len(), 7);
        assert_eq!(names[6], ["_iMC"]);
    }
    drop(connect);
    log.assert_closes(1).await;
    let close = [
        "TVRCSessionStop",
        "_interest -SupportedActions",
        "_interest -NowPlayingInfo",
        "_interest -SiriStatus",
        "_interest -MediaControlStatus",
        "_interest -_iMC",
        "_sessionStop",
    ];
    assert_eq!(close_labels(&log), close);
}

/// Without an answer to the `FetchMediaControlStatus` of the connect, the
/// connect returns at the step limit with the legacy form. The fetch is no
/// silent timeout. The flags are not there when the connect returns: they
/// come with the `_iMC` event that follows the registration.
#[tokio::test]
async fn unanswered_fetch_gives_the_legacy_form_at_the_step_limit() {
    let log = Log {
        media_fetch: MediaFetch::Silent,
        media_flags: Some(0x003),
        ..Log::default()
    };
    let (client, log, elapsed) = connect_with_step_limit(log, 1).await;
    // The paused clock moves in steps of 1 ms.
    assert!(elapsed >= Duration::from_secs(5), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(5100), "{elapsed:?}");
    assert_eq!(client.media_controls(), None);
    let mut events = client.events();
    let event = tokio::time::timeout(WAIT_LIMIT, events.recv()).await;
    let flags = MediaControlFlags::PLAY | MediaControlFlags::PAUSE;
    assert_eq!(event.unwrap().unwrap(), Event::MediaControl(flags));
    assert_eq!(client.media_controls(), Some(flags));
    // The fetch without an answer was not counted: one silent timeout
    // would close the connection.
    assert!(client.is_connected());
    client.media(companion::MediaControl::Pause).await.unwrap();
    assert_eq!(media_commands(&log), [(2, MediaForm::Legacy)]);
    assert_eq!(count_of(&log, "MediaControlCommand"), 0);
    // The registration was queued at the step limit, after all else.
    let labels = labels(&log);
    assert_eq!(labels[..START.len()], START);
    assert_eq!(labels[START.len()..], ["_interest +_iMC", "_mcc"]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An answer to the `FetchMediaControlStatus` of the connect that comes
/// after the step limit is dropped: the form stays the legacy form, and
/// the flags of the answer reach neither `media_controls` nor the
/// receivers of `events()`.
#[tokio::test]
async fn late_fetch_answer_is_dropped() {
    // The held answer has the flags 0x103.
    let log = Log {
        media_fetch: MediaFetch::Late,
        ..Log::default()
    };
    let (client, log, elapsed) = connect_with_step_limit(log, 2).await;
    assert!(elapsed >= Duration::from_secs(5), "{elapsed:?}");
    let mut events = client.events();
    wait_for_flags(&client, &mut events).await;
    // Other flags than the ones of the held answer.
    let legacy = media_event(MediaForm::Legacy, Some(0x003));
    device_sends_media(&client, &log, &[legacy]).await;
    let flags = Some(MediaControlFlags(0x003));
    assert_eq!(client.media_controls(), flags);
    while events.try_recv().is_ok() {}
    log.lock().unwrap().release(Held::MediaFetch);
    log.wait(|l| l.held.is_empty() && l.released.is_empty())
        .await;
    // Its answer comes after the late one.
    settle(&client).await;
    assert_eq!(client.media_controls(), flags);
    assert_no_event(&mut events);
    client.media(companion::MediaControl::Play).await.unwrap();
    assert_eq!(media_commands(&log), [(1, MediaForm::Legacy)]);
    assert_eq!(count_of(&log, "MediaControlCommand"), 0);
    assert_eq!(count_of(&log, "FetchMediaControlStatus"), 1);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An answer without an error and without flags gives the status form, and
/// the flags stay unknown until an event comes.
#[tokio::test]
async fn fetch_answer_without_flags_gives_the_status_form() {
    let (client, log) = connect_with(Log {
        media_fetch: MediaFetch::NoFlags,
        ..Log::default()
    })
    .await;
    assert_eq!(client.media_controls(), None);
    let mut events = client.events();
    client.media(companion::MediaControl::Play).await.unwrap();
    assert_eq!(media_commands(&log), [(1, MediaForm::Status)]);
    assert_eq!(client.media_controls(), None);
    assert_no_event(&mut events);
    let status = media_event(MediaForm::Status, Some(0x103));
    device_sends_media(&client, &log, &[status]).await;
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(count_of(&log, "_mcc"), 0);
    assert!(!interest_names(&log, "_iMC"));
}

/// The form belongs to one connection: after a connection in the legacy
/// form, a new one to a device that answers the fetch uses the status
/// form.
#[tokio::test]
async fn new_connection_gets_its_own_form() {
    let (creds, controller) = pair().await;
    let log = Fake::new(log_in(MediaForm::Legacy));
    for form in [MediaForm::Legacy, MediaForm::Status] {
        log.lock().unwrap().media_fetch = log_in(form).media_fetch;
        let (client_io, device_io) = tokio::io::duplex(8192);
        spawn_fake(
            &log,
            device_session(device_io, controller.clone(), log.clone()),
        );
        let client = companion::Client::connect_stream(client_io, &creds, &options())
            .await
            .unwrap();
        client.media(companion::MediaControl::Play).await.unwrap();
        client.close().await.unwrap();
    }
    log.assert_closes(2).await;
    let commands = [(1, MediaForm::Legacy), (1, MediaForm::Status)];
    assert_eq!(media_commands(&log), commands);
    let labels = labels(&log);
    let registrations = labels.iter().filter(|l| *l == "_interest +_iMC");
    assert_eq!(registrations.count(), 1);
    // The close of the first connection removed `_iMC`. The close of the
    // second one did not.
    let removals = labels.iter().filter(|l| *l == "_interest -_iMC");
    assert_eq!(removals.count(), 1);
    let second = labels.iter().rposition(|l| l == "_systemInfo").unwrap();
    assert!(!labels[second..].iter().any(|l| l.contains("_iMC")));
}

/// In the status form, a `MediaControlStatus` event sets the flags and
/// gives one `Event::MediaControl`. An event without the flags key gives
/// flags 0.
#[tokio::test]
async fn status_event_sets_the_flags() {
    let (client, log) = connect_with(Log {
        media_flags: Some(0x003),
        ..Log::default()
    })
    .await;
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x003)));
    let mut events = client.events();
    let status = media_event(MediaForm::Status, Some(0x103));
    device_sends_media(&client, &log, &[status]).await;
    let flags = MediaControlFlags::PLAY | MediaControlFlags::PAUSE | MediaControlFlags::VOLUME;
    assert_eq!(client.media_controls(), Some(flags));
    assert_eq!(next_event(&mut events), Event::MediaControl(flags));
    assert_no_event(&mut events);
    let no_key = media_event(MediaForm::Status, None);
    device_sends_media(&client, &log, &[no_key]).await;
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0)));
    let none = Event::MediaControl(MediaControlFlags(0));
    assert_eq!(next_event(&mut events), none);
    assert_no_event(&mut events);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// When the device sends both flags events for one change, only the one of
/// the form in use sets the flags, and the receivers get one
/// `Event::MediaControl`.
#[tokio::test]
async fn both_flags_events_give_one_event() {
    let status = |flags| media_event(MediaForm::Status, Some(flags));
    let legacy = |flags| media_event(MediaForm::Legacy, Some(flags));
    // The status form: `_iMC` is ignored, before and after the other one.
    let (client, log) = connect().await;
    let mut events = client.events();
    device_sends_media(&client, &log, &[legacy(0x003), status(0x503)]).await;
    let flags = MediaControlFlags(0x503);
    assert_eq!(client.media_controls(), Some(flags));
    assert_eq!(next_event(&mut events), Event::MediaControl(flags));
    assert_no_event(&mut events);
    device_sends_media(&client, &log, &[legacy(0x001)]).await;
    assert_eq!(client.media_controls(), Some(flags));
    assert_no_event(&mut events);
    client.close().await.unwrap();
    log.assert_closes(1).await;

    // The legacy form: `MediaControlStatus` is ignored.
    let (client, log) = connect_in(MediaForm::Legacy).await;
    let mut events = client.events();
    wait_for_flags(&client, &mut events).await;
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
    device_sends_media(&client, &log, &[status(0x503), legacy(0x003)]).await;
    let flags = MediaControlFlags::PLAY | MediaControlFlags::PAUSE;
    assert_eq!(client.media_controls(), Some(flags));
    assert_eq!(next_event(&mut events), Event::MediaControl(flags));
    assert_no_event(&mut events);
    device_sends_media(&client, &log, &[status(0x001)]).await;
    assert_eq!(client.media_controls(), Some(flags));
    assert_no_event(&mut events);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A flags event that comes before the answer to the fetch of the connect
/// is ignored: the form is not set yet.
#[tokio::test]
async fn flags_event_before_the_fetch_answer_is_ignored() {
    // A status event, then an answer without flags: no flags.
    let (client, log) = connect_with(Log {
        media_fetch: MediaFetch::NoFlags,
        media_events_before_fetch: vec![media_event(MediaForm::Status, Some(0x003))],
        ..Log::default()
    })
    .await;
    assert_eq!(client.media_controls(), None);
    settle(&client).await;
    assert_eq!(client.media_controls(), None);
    assert_eq!(log.lock().unwrap().media_events_before_fetch, []);
    client.close().await.unwrap();
    log.assert_closes(1).await;

    // A legacy event, then an answer with flags: the flags of the answer.
    let (client, log) = connect_with(Log {
        media_events_before_fetch: vec![media_event(MediaForm::Legacy, Some(0x003))],
        ..Log::default()
    })
    .await;
    let flags = MediaControlFlags::PLAY | MediaControlFlags::PAUSE | MediaControlFlags::VOLUME;
    assert_eq!(client.media_controls(), Some(flags));
    settle(&client).await;
    assert_eq!(client.media_controls(), Some(flags));
    assert_eq!(log.lock().unwrap().media_events_before_fetch, []);
    client.close().await.unwrap();
    log.assert_closes(1).await;

    // Both events, then an error answer: the flags of the `_iMC` event
    // that follows the registration.
    let both = [MediaForm::Status, MediaForm::Legacy].map(|form| media_event(form, Some(0x003)));
    let (client, log) = connect_with(Log {
        media_fetch: MediaFetch::Refuse,
        media_events_before_fetch: both.to_vec(),
        ..Log::default()
    })
    .await;
    let mut events = client.events();
    wait_for_flags(&client, &mut events).await;
    assert_eq!(client.media_controls(), Some(flags));
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A `MediaControlStatus` event that comes right after the answer to the
/// fetch of the connect is read after the answer: its flags are there when
/// the connect returns. The device holds the answer to `TVRCSessionStart`
/// until it sent both, so the connect returns after them.
#[tokio::test]
async fn status_event_right_after_the_fetch_answer_is_read() {
    let (client, log) = connect_with(Log {
        media_flags: Some(0x003),
        media_events_after_fetch: vec![media_event(MediaForm::Status, Some(0x103))],
        tv_remote_start: Answer::Held,
        release_after_media_fetch: Some(Held::TvRemote),
        ..Log::default()
    })
    .await;
    let flags = MediaControlFlags::PLAY | MediaControlFlags::PAUSE | MediaControlFlags::VOLUME;
    assert_eq!(client.media_controls(), Some(flags));
    {
        let l = log.lock().unwrap();
        assert_eq!(l.media_events_after_fetch, []);
        assert_eq!(l.release_after_media_fetch, None);
    }
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// In the status form each command except `SetCaptionSettings` goes as
/// `MediaControlCommand` with its code, `SkipBy` with its seconds and
/// `SetVolume` with its volume. No `_mcc` is sent.
#[tokio::test]
async fn each_command_uses_the_status_form() {
    use companion::MediaControl as M;

    let (client, log) = connect().await;
    let commands = [
        M::Play,
        M::Pause,
        M::NextTrack,
        M::PreviousTrack,
        M::GetVolume,
        M::SetVolume(0.5),
        M::SkipBy(10.0),
        M::FastForwardBegin,
        M::FastForwardEnd,
        M::RewindBegin,
        M::RewindEnd,
        M::GetCaptionSettings,
    ];
    for command in commands {
        client.media(command).await.unwrap();
    }
    // The device logs the commands 5 and 6 on their own.
    let codes = [1, 2, 3, 4, 7, 8, 9, 10, 11, 12];
    assert_eq!(media_commands(&log), codes.map(|c| (c, MediaForm::Status)));
    {
        let l = log.lock().unwrap();
        assert_eq!(l.volume_reads, [MediaForm::Status]);
        // Read from `MessageKeyVolume` and `MessageKeySkipSeconds`.
        assert_eq!(l.volume, Some(0.5));
        assert_eq!(l.skip, Some(10.0));
    }
    assert_eq!(count_of(&log, "MediaControlCommand"), commands.len());
    // Limited to 1.0 on the wire.
    client.media(M::SetVolume(2.0)).await.unwrap();
    assert_eq!(log.lock().unwrap().volume, Some(1.0));
    client.media(M::SkipBy(-10.0)).await.unwrap();
    assert_eq!(log.lock().unwrap().skip, Some(-10.0));
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(count_of(&log, "_mcc"), 0);
}

/// `volume` and `set_volume` use the form of the connection:
/// `MediaControlCommand` with `MessageKeyVolume`, or `_mcc` with `_vol`.
#[tokio::test]
async fn volume_calls_use_the_form_of_the_connection() {
    for form in [MediaForm::Status, MediaForm::Legacy] {
        let (client, log) = connect_in(form).await;
        log.lock().unwrap().reply_volume = Some(0.5);
        assert_eq!(client.volume().await.unwrap(), 0.5, "{form:?}");
        client.set_volume(0.4).await.unwrap();
        client.close().await.unwrap();
        log.assert_closes(1).await;
        {
            let l = log.lock().unwrap();
            assert_eq!(l.volume_reads, [form]);
            // The device reads the volume from the key of the form.
            assert_eq!(l.volume, Some(f64::from(0.4_f32)), "{form:?}");
        }
        let (used, other) = match form {
            MediaForm::Status => ("MediaControlCommand", "_mcc"),
            MediaForm::Legacy => ("_mcc", "MediaControlCommand"),
        };
        assert_eq!(count_of(&log, used), 2, "{form:?}");
        assert_eq!(count_of(&log, other), 0, "{form:?}");
    }
}

/// A `MediaControlCommand` that the device answers with an error returns
/// that error. It is not sent again as `_mcc`.
#[tokio::test]
async fn failed_status_command_has_no_fallback() {
    let (client, log) = connect().await;
    log.lock().unwrap().media_command = MediaCommandAnswer::Error;
    let err = client
        .media(companion::MediaControl::Play)
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            Error::Companion(ratv_companion::Error::Device { code: -6705, .. })
        ),
        "{err}"
    );
    let err = client.volume().await.unwrap_err();
    assert!(matches!(err, Error::Companion(_)), "{err}");
    log.lock().unwrap().media_command = MediaCommandAnswer::Accept;
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(media_commands(&log), [(1, MediaForm::Status)]);
    assert_eq!(count_of(&log, "MediaControlCommand"), 2);
    assert_eq!(count_of(&log, "_mcc"), 0);
}

/// A `MediaControlCommand` without an answer fails with `NoAnswer` and
/// counts as a silent timeout, as a `_mcc` does: with one allowed, the
/// connection closes. It is not sent again as `_mcc`.
#[tokio::test]
async fn status_command_without_answer_has_no_fallback() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut opts = ClientOptions::default();
    // Short, so the command without an answer ends soon.
    opts.timeout = Duration::from_millis(100);
    opts.connect_timeout = Some(WAIT_LIMIT);
    opts.max_silent_timeouts = 1;
    let client = companion::Client::connect_stream(client_io, &creds, &opts)
        .await
        .unwrap();
    log.lock().unwrap().media_command = MediaCommandAnswer::Silent;
    let err = client
        .media(companion::MediaControl::Pause)
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::NoAnswer("MediaControlCommand")),
        "{err}"
    );
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    log.assert_closes(1).await;
    assert_eq!(media_commands(&log), [(2, MediaForm::Status)]);
    assert_eq!(count_of(&log, "_mcc"), 0);
}

/// A `SkipBy` value that is not finite and a `SetVolume` value of NaN fail
/// with `InvalidArgument` and send nothing, in both forms.
#[tokio::test]
async fn invalid_media_values_send_nothing() {
    use companion::MediaControl::{SetVolume, SkipBy};

    for form in [MediaForm::Status, MediaForm::Legacy] {
        let (client, log) = connect_in(form).await;
        settle(&client).await;
        let before = log.lock().unwrap().seen.messages.len();
        for (command, argument) in [
            (SkipBy(f64::NAN), Argument::Seconds),
            (SkipBy(f64::INFINITY), Argument::Seconds),
            (SetVolume(f64::NAN), Argument::Volume),
        ] {
            let err = client.media(command).await.unwrap_err();
            assert!(
                matches!(err, Error::InvalidArgument(a) if a == argument),
                "{form:?}: {err}"
            );
        }
        let err = client.set_volume(f32::NAN).await.unwrap_err();
        assert!(
            matches!(err, Error::InvalidArgument(Argument::Volume)),
            "{form:?}: {err}"
        );
        settle(&client).await;
        {
            let l = log.lock().unwrap();
            // Only the request of the second `settle`.
            assert_eq!(l.seen.messages.len(), before + 1, "{form:?}");
            assert_eq!((l.skip, l.volume), (None, None), "{form:?}");
        }
        client.close().await.unwrap();
        log.assert_closes(1).await;
    }
}

/// A media control call after `close` fails with `Closed` and sends
/// nothing, in both forms.
#[tokio::test]
async fn media_calls_after_close_send_nothing() {
    for form in [MediaForm::Status, MediaForm::Legacy] {
        let (client, log) = connect_in(form).await;
        client.close().await.unwrap();
        for err in [
            client
                .media(companion::MediaControl::Play)
                .await
                .unwrap_err(),
            client.volume().await.unwrap_err(),
            client.set_volume(0.5).await.unwrap_err(),
        ] {
            assert!(matches!(err, Error::Closed), "{form:?}: {err}");
            assert!(err.is_not_sent());
        }
        log.assert_closes(1).await;
        assert_eq!(count_of(&log, "MediaControlCommand"), 0, "{form:?}");
        assert_eq!(count_of(&log, "_mcc"), 0, "{form:?}");
    }
}

/// In the status form, the answer to the flags fetch of a refresh gives one
/// `Event::MediaControl`, also when the flags did not change.
#[tokio::test]
async fn refresh_gives_an_event_for_the_same_flags() {
    let (client, log) = connect_with(Log {
        media_flags: Some(0x001),
        ..Log::default()
    })
    .await;
    let flags = MediaControlFlags::PLAY;
    assert_eq!(client.media_controls(), Some(flags));
    let mut events = client.events();
    client.refresh().await.unwrap();
    assert_eq!(client.media_controls(), Some(flags));
    assert_eq!(next_event(&mut events), Event::MediaControl(flags));
    assert_no_event(&mut events);
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert!(!interest_names(&log, "_iMC"));
}

/// `refresh` does not wait for the answer to its flags fetch. An answer
/// that comes after `refresh` returned sets the flags and gives one
/// `Event::MediaControl`.
#[tokio::test]
async fn refresh_flags_answer_after_return_is_read() {
    let (client, log) = connect().await;
    let mut events = client.events();
    {
        let mut l = log.lock().unwrap();
        l.media_fetch = MediaFetch::Late;
        l.media_flags = Some(0x603);
    }
    client.refresh().await.unwrap();
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
    assert_no_event(&mut events);
    log.lock().unwrap().release(Held::MediaFetch);
    let event = tokio::time::timeout(WAIT_LIMIT, events.recv()).await;
    let flags = MediaControlFlags(0x603);
    assert_eq!(event.unwrap().unwrap(), Event::MediaControl(flags));
    assert_eq!(client.media_controls(), Some(flags));
    settle(&client).await;
    assert_no_event(&mut events);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A flags fetch of a refresh that gets no answer is no timeout: `refresh`
/// returns `Ok`, and the connection stays open also with one allowed
/// silent timeout.
#[tokio::test]
async fn refresh_flags_fetch_without_answer_is_no_timeout() {
    let (client, log, _) = connect_with_step_limit(Log::default(), 1).await;
    log.lock().unwrap().media_fetch = MediaFetch::Silent;
    let mut events = client.events();
    client.refresh().await.unwrap();
    // Past the limit of a request.
    tokio::time::sleep(WAIT_LIMIT * 2).await;
    assert!(client.is_connected());
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
    assert_no_event(&mut events);
    client.press(HidCommand::Select).await.unwrap();
    {
        let l = log.lock().unwrap();
        assert_eq!(l.seen.media_fetches.len(), 2);
        assert_eq!(l.now_playing_fetches, 2);
    }
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An error answer to the flags fetch of a refresh changes nothing: the
/// flags and the form stay, and no event is sent.
#[tokio::test]
async fn refresh_flags_fetch_error_changes_nothing() {
    let (client, log) = connect().await;
    let mut events = client.events();
    {
        let mut l = log.lock().unwrap();
        l.media_fetch = MediaFetch::Error;
        l.media_flags = Some(0x603);
    }
    client.refresh().await.unwrap();
    // Its answer comes after the error answer.
    settle(&client).await;
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0x103)));
    assert_no_event(&mut events);
    client.media(companion::MediaControl::Play).await.unwrap();
    assert_eq!(media_commands(&log), [(1, MediaForm::Status)]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().seen.media_fetches.len(), 2);
    assert_eq!(count_of(&log, "_mcc"), 0);
    assert!(!interest_names(&log, "_iMC"));
}

/// Two refresh calls, and the device answers only the second flags fetch:
/// one `Event::MediaControl`, with the flags of that answer.
#[tokio::test]
async fn second_refresh_answer_alone_gives_one_event() {
    let (client, log) = connect().await;
    let mut events = client.events();
    {
        let mut l = log.lock().unwrap();
        l.silent_media_fetches = 1;
        l.media_flags = Some(0x003);
    }
    client.refresh().await.unwrap();
    assert_no_event(&mut events);
    client.refresh().await.unwrap();
    let flags = MediaControlFlags::PLAY | MediaControlFlags::PAUSE;
    assert_eq!(client.media_controls(), Some(flags));
    assert_eq!(next_event(&mut events), Event::MediaControl(flags));
    assert_no_event(&mut events);
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().seen.media_fetches.len(), 3);
}

/// Two refresh calls whose flags answers come later, the older one first:
/// the answer to the older fetch is dropped, so the receivers get one
/// `Event::MediaControl`, with the flags of the second answer.
#[tokio::test]
async fn older_refresh_flags_answer_is_dropped() {
    let (client, log) = connect().await;
    let mut events = client.events();
    {
        let mut l = log.lock().unwrap();
        l.media_fetch = MediaFetch::Late;
        // The flags of the first held answer.
        l.media_flags = Some(0x001);
    }
    client.refresh().await.unwrap();
    // The flags of the second held answer.
    log.lock().unwrap().media_flags = Some(0x603);
    client.refresh().await.unwrap();
    assert_no_event(&mut events);
    let held = |l: &Log| {
        l.held
            .iter()
            .filter(|(_, h, _)| *h == Held::MediaFetch)
            .count()
    };
    assert_eq!(held(&log.lock().unwrap()), 2);
    log.lock().unwrap().release(Held::MediaFetch);
    log.wait(|l| held(l) == 0).await;
    // Its answer comes after the two held ones.
    settle(&client).await;
    let flags = MediaControlFlags(0x603);
    assert_eq!(client.media_controls(), Some(flags));
    assert_eq!(next_event(&mut events), Event::MediaControl(flags));
    assert_no_event(&mut events);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// With a full outbox, `refresh` fails with `QueueFull` in both forms and
/// sends neither its flags request nor a fetch.
#[tokio::test]
async fn refresh_with_full_outbox_sends_nothing() {
    for form in [MediaForm::Status, MediaForm::Legacy] {
        let mut opts = options();
        opts.max_silent_timeouts = 0;
        let log = Fake::new(log_in(form));
        let (client, log, blocked) = connect_gated_options(log, opts).await;
        let mut events = client.events();
        wait_for_flags(&client, &mut events).await;
        settle(&client).await;
        let before = labels(&log).len();
        block_writes(&client, &blocked).await;
        fill_outbox(&client).await;
        let err = client.refresh().await.unwrap_err();
        assert!(matches!(err, Error::QueueFull), "{form:?}: {err}");
        assert!(err.is_not_sent());
        unblock_writes(&blocked);
        settle_full(&client).await;
        // Only what filled the outbox, and the volume read of
        // `settle_full`.
        let command = match form {
            MediaForm::Status => "MediaControlCommand",
            MediaForm::Legacy => "_mcc",
        };
        let sent = labels(&log)[before..].to_vec();
        assert_eq!(sent.last().map(String::as_str), Some(command), "{form:?}");
        assert!(
            sent.iter()
                .all(|l| l == "silent" || l == "filler" || l == command),
            "{form:?}: {sent:?}"
        );
        assert_eq!(log.lock().unwrap().now_playing_fetches, 1, "{form:?}");
        // The next refresh works.
        client.refresh().await.unwrap();
        assert_eq!(log.lock().unwrap().now_playing_fetches, 2, "{form:?}");
        client.close().await.unwrap();
        log.assert_closes(1).await;
    }
}

/// In the legacy form, `close` removes `_iMC` right after
/// `MediaControlStatus`: eight removals, each with one name.
#[tokio::test]
async fn close_in_the_legacy_form_removes_imc() {
    let (client, log) = connect_in(MediaForm::Legacy).await;
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(close_labels(&log), legacy_close());
    let l = log.lock().unwrap();
    let removals = l.seen.messages.iter().filter(|m| m.deregister.is_some());
    let removals: Vec<_> = removals.collect();
    assert_eq!(removals.len(), 8);
    for m in removals {
        assert_eq!(m.register, None, "{m:?}");
        assert_eq!(m.deregister.as_ref().map(Vec::len), Some(1), "{m:?}");
    }
}

/// A connect that fails at `_systemInfo` after the session started closes
/// in the legacy form when the fetch got an error answer, a held answer or
/// no answer: the close removes `MediaControlStatus` and then `_iMC`.
#[tokio::test]
async fn failed_connect_in_the_legacy_form_removes_imc() {
    for fetch in [MediaFetch::Refuse, MediaFetch::Late, MediaFetch::Silent] {
        let (creds, controller) = pair().await;
        let log = Fake::new(Log {
            fail_system_info: true,
            media_fetch: fetch,
            ..Log::default()
        });
        let (client_io, device_io) = tokio::io::duplex(8192);
        spawn_fake(&log, device_session(device_io, controller, log.clone()));
        // Without an answer to the fetch, the connect ends at its step
        // limit.
        pause_clock();
        let opts = step_options();
        let connect = companion::Client::connect_stream(client_io, &creds, &opts);
        let err = tokio::time::timeout(WAIT_LIMIT, connect)
            .await
            .unwrap()
            .err()
            .unwrap();
        assert!(
            matches!(
                err,
                Error::Companion(ratv_companion::Error::Device { code: 58_822, .. })
            ),
            "{fetch:?}: {err}"
        );
        log.assert_closes(1).await;
        assert_eq!(close_labels(&log), legacy_close(), "{fetch:?}");
        let labels = labels(&log);
        let registrations = labels.iter().filter(|l| *l == "_interest +_iMC");
        assert_eq!(registrations.count(), 1, "{fetch:?}");
        tokio::time::resume();
    }
}

/// A connect future that is dropped while the device holds the answers to
/// the fetch and to `TVRCSessionStart` has no media control form: the
/// close removes `MediaControlStatus` and not `_iMC`.
#[tokio::test]
async fn dropped_connect_without_a_form_removes_no_imc() {
    let (connect, log) = waiting_connect(Log {
        media_fetch: MediaFetch::Late,
        tv_remote_start: Answer::Held,
        ..Log::default()
    })
    .await;
    drop(connect);
    log.assert_closes(1).await;
    let close = close_before_text();
    assert!(close.contains(&"_interest -MediaControlStatus"));
    assert_eq!(
        labels(&log),
        [&START[..QUEUED_AT_ONCE], close.as_slice()].concat()
    );
    assert!(!interest_names(&log, "_iMC"));
}

#[tokio::test]
async fn now_playing_read_when_connecting() {
    let (client, log) = connect().await;
    let np = client.now_playing().borrow().clone();
    assert_eq!(np.title.as_deref(), Some("Nocturne"));
    assert_eq!(np.state, Some(companion::PlaybackState::Playing));
    assert_eq!(np.artwork.as_deref(), Some(&b"jpeg"[..]));
    drop(client);
    log.assert_closes(1).await;
}

/// The power state is read when connecting, and each power state event
/// updates it. The last value stays after the close.
#[tokio::test]
async fn power_state_read_when_connecting() {
    let (client, log) = connect().await;
    assert_eq!(client.last_power_state(), AttentionState::Awake);
    drop(client);
    log.assert_closes(1).await;
    let (client, log) = connect_with(Log {
        attention: Some(2),
        ..Log::default()
    })
    .await;
    assert_eq!(client.last_power_state(), AttentionState::Screensaver);
    client.request(&SendSystemStatus(1)).await.unwrap();
    assert_eq!(client.last_power_state(), AttentionState::Asleep);
    client.request(&SendSystemStatus(3)).await.unwrap();
    assert_eq!(client.last_power_state(), AttentionState::Awake);
    client.close().await.unwrap();
    assert_eq!(client.last_power_state(), AttentionState::Awake);
    log.assert_closes(1).await;
}

/// A power state event that comes before the answer to the connect fetch
/// is kept.
#[tokio::test]
async fn power_state_event_before_fetch_answer_is_kept() {
    let (client, log) = connect_with(Log {
        status_event: Some(1),
        ..Log::default()
    })
    .await;
    assert_eq!(client.last_power_state(), AttentionState::Asleep);
    drop(client);
    log.assert_closes(1).await;
}

/// An unknown power state from an event that comes before the answer to the
/// connect fetch is kept too.
#[tokio::test]
async fn unknown_power_state_event_before_fetch_answer_is_kept() {
    let (client, log) = connect_with(Log {
        status_event: Some(0),
        ..Log::default()
    })
    .await;
    assert_eq!(client.last_power_state(), AttentionState::Unknown);
    drop(client);
    log.assert_closes(1).await;
}

/// An answer to `power_state` does not replace a state from an event.
#[tokio::test]
async fn power_state_answer_does_not_replace_event() {
    let (client, log) = connect().await;
    client.request(&SendSystemStatus(2)).await.unwrap();
    assert_eq!(client.power_state().await.unwrap(), AttentionState::Awake);
    assert_eq!(client.last_power_state(), AttentionState::Screensaver);
    drop(client);
    log.assert_closes(1).await;
}

/// An optional request that gets no answer does not start the connect again.
#[tokio::test]
async fn connect_without_optional_answer() {
    let (creds, controller) = pair().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Fake::new(Log {
        no_now_playing: true,
        ..Log::default()
    });
    let device_log = log.clone();
    let accepted = Arc::new(AtomicUsize::new(0));
    let count = accepted.clone();
    spawn_fake(&log, async move {
        loop {
            let (tcp, _) = listener.accept().await.unwrap();
            count.fetch_add(1, Ordering::Relaxed);
            spawn_fake(
                &device_log,
                device_session(tcp, controller.clone(), device_log.clone()),
            );
        }
    });
    let client = companion::Client::connect(addr, &creds, &no_now_playing_options())
        .await
        .unwrap();
    assert!(client.is_connected());
    assert_eq!(client.now_playing().borrow().title, None);
    assert_eq!(accepted.load(Ordering::Relaxed), 1);
    drop(client);
    log.assert_closes(1).await;
}

/// A connect that fails after the session started sends the close messages
/// in the background. The touch and text sessions started before the error.
#[tokio::test]
async fn failed_connect_stops_session() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        fail_system_info: true,
        late_system_info_error: true,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let err = companion::Client::connect_stream(client_io, &creds, &options())
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::Companion(ratv_companion::Error::Device { .. })),
        "{err}"
    );
    log.assert_closes(1).await;
    assert_eq!(labels(&log), [START.as_slice(), &CLOSE].concat());
}

/// After a now playing event that cannot be read, the first one that can be
/// read counts as a change, also when it is empty.
#[tokio::test]
async fn first_now_playing_event_is_a_change() {
    let (client, log) = connect_with(Log {
        late_now_playing: true,
        ..Log::default()
    })
    .await;
    let mut rx = client.now_playing();
    rx.borrow_and_update();
    client.accounts().await.unwrap();
    assert!(rx.has_changed().unwrap());
    assert_eq!(*rx.borrow_and_update(), companion::NowPlaying::default());
    drop(client);
    log.assert_closes(1).await;
}

/// The screen event that answers the connect fetch is not sent to `events`,
/// also when it comes after connect. The next one is.
#[tokio::test]
async fn late_screen_fetch_answer_not_sent() {
    let (client, log) = connect_with(Log {
        late_screen: true,
        ..Log::default()
    })
    .await;
    assert_eq!(client.guide_supported(), None);
    let mut events = client.events();
    client.accounts().await.unwrap();
    assert_eq!(client.guide_supported(), Some(false));
    let mut screens = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let Event::ScreenChanged { guide_supported } = event {
            screens.push(guide_supported);
        }
    }
    assert_eq!(screens, [false]);
    drop(client);
    log.assert_closes(1).await;
}

/// A `Siri` kept over a close gives `Closed`, not `SiriActive`.
#[tokio::test]
async fn siri_kept_over_close() {
    let (client, log) = connect().await;
    let kept = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    client.close().await.unwrap();
    let err = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, Error::Closed), "{err}");
    let mut kept = kept;
    let err = kept.send(&[1, 2, 3]).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    #[cfg(feature = "opus")]
    {
        let err = kept.push_pcm(&[0; 320]).await.unwrap_err();
        assert!(matches!(err, Error::Closed), "{err}");
    }
    // The release cannot be sent.
    let err = kept.finish().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
}

#[tokio::test]
async fn siri_off_fails_before_start() {
    let (client, log) = connect_with(Log {
        siri_off: true,
        ..Log::default()
    })
    .await;
    assert_eq!(client.siri_enabled(), Some(false));
    assert!(matches!(
        client.start_siri(&companion::SiriOptions::default()).await,
        Err(Error::SiriDisabled)
    ));
    settle(&client).await;
    assert_eq!(log.lock().unwrap().siri, Vec::<String>::new());
    // Not `SiriDisabled` from the last value, so `is_closed` is true.
    client.close().await.unwrap();
    let err = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
}

#[tokio::test]
async fn siri_status_event_updates_state() {
    struct TurnSiriOff;
    impl ratv_companion::message::Outgoing for TurnSiriOff {
        const ID: &str = "turnSiriOff";
        fn content(&self, e: &mut Encoder<'_>) {
            empty(e);
        }
    }
    let (client, log) = connect().await;
    let mut events = client.events();
    client.request(&TurnSiriOff).await.unwrap();
    let event = tokio::time::timeout(WAIT_LIMIT, events.recv()).await;
    assert_eq!(
        event.unwrap().unwrap(),
        Event::SiriStatus { enabled: false }
    );
    assert_eq!(client.siri_enabled(), Some(false));
    assert!(matches!(
        client.start_siri(&companion::SiriOptions::default()).await,
        Err(Error::SiriDisabled)
    ));
    drop(client);
    log.assert_closes(1).await;
}

#[tokio::test]
async fn media_control_event_updates_state() {
    struct ClosePlayer;
    impl ratv_companion::message::Outgoing for ClosePlayer {
        const ID: &str = "closePlayer";
        fn content(&self, e: &mut Encoder<'_>) {
            empty(e);
        }
    }
    let (client, log) = connect().await;
    let mut events = client.events();
    client.request(&ClosePlayer).await.unwrap();
    let event = tokio::time::timeout(WAIT_LIMIT, events.recv()).await;
    assert_eq!(
        event.unwrap().unwrap(),
        Event::MediaControl(MediaControlFlags(0))
    );
    // In the status form, `_iMC` sends no event.
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0)));
    client.close().await.unwrap();
    assert_eq!(client.media_controls(), Some(MediaControlFlags(0)));
    log.assert_closes(1).await;
}

/// Waits until the device got the answers to `count` `_siriEndpoint`
/// requests, so the client has read them.
async fn endpoints_answered(log: &Fake, count: usize) {
    log.wait(|l| l.siri.iter().filter(|s| *s == "endpoint reply").count() >= count)
        .await;
}

/// An endpoint does not end the session, as for the iPhone remote: `ended`
/// stays false, the audio after it is sent, and `finish` sends the key up
/// and then `_siriStop`.
#[tokio::test]
async fn siri_endpoint() {
    let (client, log) = connect().await;
    // No wait for the time of the next event.
    pause_clock();
    let mut events = client.events();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for size in [99, 1, 1, 1, 1] {
        siri.send(&vec![0; size]).await.unwrap();
    }
    endpoints_answered(&log, 1).await;
    assert!(!siri.ended());
    // A full event after the endpoint, and a packet that `finish` sends.
    for _ in 0..6 {
        siri.send(&[2]).await.unwrap();
    }
    assert!(!siri.ended());
    assert_eq!(
        format!("{siri:?}"),
        "Siri { packets: 10, kept: 1, held: true, ended: false, ptt_flags: false, .. }"
    );
    siri.finish().await.unwrap();
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        [
            "click",
            "down",
            "start",
            "99+1+1+1+1",
            "endpoint reply",
            "1+1+1+1+1",
            "1",
            "up",
            "stop"
        ]
    );
    // Other subscribers get the event.
    assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|e| e == Event::SiriEndpoint));
    // A new session after one with an endpoint works.
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    assert!(!siri.ended());
    siri.send(&[4]).await.unwrap();
    siri.finish().await.unwrap();
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[9..],
        ["click", "down", "start", "1", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// An endpoint before any audio, for example the late one of an earlier
/// session, changes nothing: the audio and the release are sent. The same
/// holds for an endpoint while packets are kept.
#[tokio::test]
async fn siri_endpoint_before_audio() {
    struct SendSiriEndpoint;
    impl ratv_companion::message::Outgoing for SendSiriEndpoint {
        const ID: &str = "sendSiriEndpoint";
        fn content(&self, e: &mut Encoder<'_>) {
            empty(e);
        }
    }
    let (client, log) = connect().await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    client.request(&SendSiriEndpoint).await.unwrap();
    assert!(!siri.ended());
    assert_eq!(
        format!("{siri:?}"),
        "Siri { packets: 0, kept: 0, held: true, ended: false, ptt_flags: false, .. }"
    );
    siri.send(&[1]).await.unwrap();
    siri.finish().await.unwrap();
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        [
            "click",
            "down",
            "start",
            "endpoint reply",
            "1",
            "up",
            "stop"
        ]
    );

    // An endpoint while packets are kept but not sent yet, then one after
    // audio.
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for _ in 0..2 {
        siri.send(&[2]).await.unwrap();
    }
    client.request(&SendSiriEndpoint).await.unwrap();
    for _ in 0..3 {
        siri.send(&[2]).await.unwrap();
    }
    client.request(&SendSiriEndpoint).await.unwrap();
    assert!(!siri.ended());
    siri.send(&[3]).await.unwrap();
    siri.finish().await.unwrap();
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[7..],
        [
            "click",
            "down",
            "start",
            "endpoint reply",
            "1+1+1+1+1",
            "endpoint reply",
            "1",
            "up",
            "stop"
        ]
    );

    // Dropped after an endpoint before audio: the release is sent.
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    client.request(&SendSiriEndpoint).await.unwrap();
    drop(siri);
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[16..],
        ["click", "down", "start", "endpoint reply", "up", "stop"]
    );

    // Audio from `push_pcm` after an endpoint is sent.
    #[cfg(feature = "opus")]
    {
        let mut siri = client
            .start_siri(&companion::SiriOptions::default())
            .await
            .unwrap();
        siri.push_pcm(&[0; 1600]).await.unwrap();
        client.request(&SendSiriEndpoint).await.unwrap();
        assert!(!siri.ended());
        siri.push_pcm(&[0; 1600]).await.unwrap();
        siri.finish().await.unwrap();
        settle(&client).await;
        let log = log.lock().unwrap();
        let tail = &log.siri[22..];
        assert_eq!(tail[..3], ["click", "down", "start"]);
        // One event of 5 packets before the endpoint and one after it.
        assert_eq!(tail[3].split('+').count(), 5);
        assert_eq!(tail[4], "endpoint reply");
        assert_eq!(tail[5].split('+').count(), 5);
        assert_eq!(tail[6..], ["up", "stop"]);
    }
    drop(client);
    log.assert_closes(1).await;
}

/// Dropping Siri after an endpoint sends the key up and then `_siriStop`.
#[tokio::test]
async fn siri_dropped_after_endpoint() {
    let (client, log) = connect().await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for size in [99, 1, 1, 1, 1] {
        siri.send(&vec![0; size]).await.unwrap();
    }
    endpoints_answered(&log, 1).await;
    drop(siri);
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        [
            "click",
            "down",
            "start",
            "99+1+1+1+1",
            "endpoint reply",
            "up",
            "stop"
        ]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// An endpoint does not end the session, so on a connection that closed
/// after it, sending and `finish` fail with `Closed`.
#[tokio::test]
async fn siri_endpoint_then_closed() {
    let (client, log) = connect().await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for size in [99, 1, 1, 1, 1] {
        siri.send(&vec![0; size]).await.unwrap();
    }
    endpoints_answered(&log, 1).await;
    assert!(!siri.ended());
    client.close().await.unwrap();
    let err = siri.send(&[3]).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    #[cfg(feature = "opus")]
    {
        let err = siri.push_pcm(&[0; 320]).await.unwrap_err();
        assert!(matches!(err, Error::Closed), "{err}");
    }
    // The release cannot be sent.
    let err = siri.finish().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
}

/// Device volumes outside 0.0 to 1.0 are limited; a value too large for f32
/// is an error. The same in both media control forms: for the volume in
/// `MessageKeyVolume` and for the one in `_vol`.
#[tokio::test]
async fn volume_limited() {
    for form in [MediaForm::Status, MediaForm::Legacy] {
        let (client, log) = connect_in(form).await;
        for (device, expected) in [(1.5, 1.0), (-0.2, 0.0), (-0.0, 0.0)] {
            log.lock().unwrap().reply_volume = Some(device);
            let volume = client.volume().await.unwrap();
            assert_eq!(volume, expected, "{form:?}");
            // Never -0.0.
            assert!(volume.is_sign_positive());
        }
        // Finite, but too large for f32.
        log.lock().unwrap().reply_volume = Some(1e300);
        let err = client.volume().await.unwrap_err();
        // The error names the key of the form.
        let key = match form {
            MediaForm::Status => "MessageKeyVolume",
            MediaForm::Legacy => "_vol",
        };
        assert!(
            matches!(
                err,
                Error::Companion(ratv_companion::Error::InvalidField(k)) if k == key
            ),
            "{form:?}: {err}"
        );
        assert_eq!(log.lock().unwrap().volume_reads, [form; 4]);
        drop(client);
        log.assert_closes(1).await;
    }
}

/// After a Menu press ended the session, sending and `finish` are not errors,
/// also on a closed connection.
#[tokio::test]
async fn siri_ended_then_closed() {
    let (client, log) = connect().await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for _ in 0..5 {
        siri.send(&[1]).await.unwrap();
    }
    client.press(HidCommand::Menu).await.unwrap();
    assert!(siri.ended());
    // The packet size is checked first.
    let err = siri.send(&vec![0; 65_536]).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::PacketSize)),
        "{err}"
    );
    client.close().await.unwrap();
    siri.send(&[3]).await.unwrap();
    #[cfg(feature = "opus")]
    siri.push_pcm(&[0; 320]).await.unwrap();
    let err = siri.send(&vec![0; 65_536]).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::PacketSize)),
        "{err}"
    );
    // The session is over on the device, so the key up that cannot be sent
    // on the closed connection is not an error.
    siri.finish().await.unwrap();
    log.assert_closes(1).await;
    // Only the Menu press sent `_siriStop`.
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "1+1+1+1+1", "stop", "menu"]
    );
}

/// A connection that closed after a Menu press ended the session, before the
/// answer to `_siriStart` was read, is no start error: `finish` returns `Ok`.
#[tokio::test]
async fn siri_ended_then_closed_before_start_answer() {
    let (client, log) = connect_with(Log {
        siri_start: SiriStartAnswer::Silent,
        ..Log::default()
    })
    .await;
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    client.press(HidCommand::Menu).await.unwrap();
    client.close().await.unwrap();
    siri.finish().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "stop", "menu"]
    );
}

/// A timeout that is too long for a sum with the time of now.
#[tokio::test]
async fn siri_with_longest_timeout() {
    let (creds, controller) = pair().await;
    let log = Fake::default();
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut opts = options();
    opts.timeout = Duration::MAX;
    opts.connect_timeout = Some(WAIT_LIMIT);
    let run = async {
        let client = companion::Client::connect_stream(client_io, &creds, &opts)
            .await
            .unwrap();
        let mut siri = client
            .start_siri(&companion::SiriOptions::default())
            .await
            .unwrap();
        siri.send(b"Voice").await.unwrap();
        siri.finish().await.unwrap();
        settle(&client).await;
        client
    };
    let client = tokio::time::timeout(WAIT_LIMIT, run).await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "5", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

#[tokio::test]
async fn siri_without_audio() {
    let (client, log) = connect().await;
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    assert!(matches!(siri.finish().await, Err(Error::SiriNoAudio)));
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

#[tokio::test]
async fn siri_ptt_flags() {
    let (client, log) = connect().await;
    let mut options = companion::SiriOptions::default();
    options.ptt_flags = true;
    let mut siri = client.start_siri(&options).await.unwrap();
    siri.send(&[1, 2]).await.unwrap();
    assert_eq!(
        format!("{siri:?}"),
        "Siri { packets: 0, kept: 1, held: true, ended: false, ptt_flags: true, .. }"
    );
    siri.finish().await.unwrap();
    // Ended by a Menu press, which sends `_siriStop`.
    let siri = client.start_siri(&options).await.unwrap();
    client.press(HidCommand::Menu).await.unwrap();
    siri.finish().await.unwrap();
    // Dropped: the drop queues `_siriStop`.
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    {
        let log = log.lock().unwrap();
        assert_eq!(
            log.siri,
            [
                "click", "down", "start", "2", "up", "stop", "click", "down", "start", "stop",
                "menu", "up", "click", "down", "start", "up", "stop"
            ]
        );
        // Each `_siriStart` and `_siriStop` has `_pttEligible` as a boolean,
        // and no `_isVT`: the fake device checks both.
        assert_eq!(log.siri_ptt, [Some(true); 6]);
    }
    drop(client);
    log.assert_closes(1).await;
}

#[tokio::test]
async fn siri_packet_too_large() {
    let (client, log) = connect().await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    let err = siri.send(&vec![0; 70_000]).await.unwrap_err();
    assert!(
        matches!(err, Error::InvalidArgument(Argument::PacketSize)),
        "{err}"
    );
    drop((siri, client));
    log.assert_closes(1).await;
}

#[cfg(feature = "opus")]
#[tokio::test]
async fn siri_pcm() {
    let (client, log) = connect().await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // 100 + 600 samples: two packets now, the rest padded by `finish`.
    siri.push_pcm(&[100; 100]).await.unwrap();
    siri.push_pcm(&[-100; 600]).await.unwrap();
    siri.finish().await.unwrap();
    drop(client);
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    assert_eq!(log.siri.len(), 6, "{:?}", log.siri);
    assert_eq!(log.siri[3].split('+').count(), 3);
}

/// Connects over an in-memory stream with a timeout of 100 ms.
async fn connect_short(log: Log, max_silent_timeouts: u32) -> (companion::Client, Fake) {
    let (creds, controller) = pair().await;
    let log = Fake::new(log);
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let mut opts = options();
    opts.timeout = Duration::from_millis(100);
    opts.connect_timeout = Some(WAIT_LIMIT);
    opts.max_silent_timeouts = max_silent_timeouts;
    let client = companion::Client::connect_stream(client_io, &creds, &opts)
        .await
        .unwrap();
    (client, log)
}

/// Queues filler events until the outbox is full.
async fn fill_outbox(client: &companion::Client) {
    let mut queued = 0;
    while client.send_event(&Filler(256 * 1024)).await.is_ok() {
        queued += 1;
        assert!(queued < 8, "outbox not full");
    }
}

/// Like [`settle`], after the outbox was full: tries again until the request
/// fits and is answered within the timeout of the client.
async fn settle_full(client: &companion::Client) {
    let retry = async {
        while client.volume().await.is_err() {
            // A sleep lets a paused clock advance, so the limit below also ends a retry
            // that never succeeds.
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    tokio::time::timeout(WAIT_LIMIT, retry).await.unwrap();
}

/// True for the error answer of the fake device to a Siri message.
const fn is_siri_refusal(err: &Error) -> bool {
    matches!(
        err,
        Error::Companion(ratv_companion::Error::Device { code: -6705, .. })
    )
}

/// The Siri setting comes from the answer to `FetchSiriStatus` when it can
/// be read, else from the system info. A `SiriStatus` event that came before
/// the answers stays.
#[tokio::test]
async fn siri_setting_read_from_fetch() {
    // (Answer to the fetch, system info says off, event that says off, result.)
    for (siri_fetch, siri_off, siri_off_event, enabled) in [
        (SiriFetch::Same, false, false, true),
        (SiriFetch::Same, true, false, false),
        // The fetch says on, the system info says off.
        (SiriFetch::On, true, false, true),
        // The fetch says off, the system info says on.
        (SiriFetch::Off, false, false, false),
        // An error answer leaves the value of the system info.
        (SiriFetch::Error, false, false, true),
        (SiriFetch::Error, true, false, false),
        // An answer that cannot be read leaves the value of the system info.
        (SiriFetch::Empty, false, false, true),
        (SiriFetch::Empty, true, false, false),
        // Both answers say on, the event before them says off.
        (SiriFetch::Same, false, true, false),
    ] {
        let (client, log) = connect_with(Log {
            siri_off,
            siri_fetch,
            siri_off_event,
            ..Log::default()
        })
        .await;
        assert_eq!(
            client.siri_enabled(),
            Some(enabled),
            "{siri_fetch:?} {siri_off} {siri_off_event}"
        );
        // The device answers the fetch only after `TVRCSessionStart`.
        assert_eq!(log.lock().unwrap().siri_fetches, 1);
        drop(client);
        log.assert_closes(1).await;
    }
}

/// A device that does not answer `FetchSiriStatus`: the connect ends at the
/// time limit of the request, and the Siri setting is the one of the system
/// info.
#[tokio::test]
async fn connect_without_siri_fetch_answer() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        siri_fetch: SiriFetch::Silent,
        siri_off: true,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let mut opts = options();
    // The one time limit of all start requests of the connect.
    let limit = Duration::from_millis(300);
    opts.connect_timeout = Some(limit);
    let start = tokio::time::Instant::now();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    // Not before the limit, and no other wait after it.
    let elapsed = start.elapsed();
    assert!(elapsed >= limit && elapsed < limit * 2, "{elapsed:?}");
    assert_eq!(client.siri_enabled(), Some(false));
    assert_eq!(log.lock().unwrap().siri_fetches, 1);
    // The connection works.
    client.press(HidCommand::Up).await.unwrap();
    drop(client);
    log.assert_closes(1).await;
}

/// `start_siri` does not wait for the answer to `_siriStart`: without an
/// answer it returns, and the audio is sent.
#[tokio::test]
async fn siri_start_does_not_wait_for_answer() {
    let (client, log) = connect_with(Log {
        siri_start: SiriStartAnswer::Silent,
        ..Log::default()
    })
    .await;
    pause_clock();
    let before = tokio::time::Instant::now();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for _ in 0..5 {
        siri.send(&[1]).await.unwrap();
    }
    log.wait(|l| l.siri.len() >= 4).await;
    // `finish` does not wait for the answer either.
    siri.finish().await.unwrap();
    // No wait for a time limit: the paused clock did not move.
    assert_eq!(before.elapsed(), Duration::ZERO);
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "1+1+1+1+1", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// An error answer to `_siriStart` fails the next `send`, `push_pcm` and
/// `finish` with that error. The audio is not sent, and Siri is released.
#[tokio::test]
async fn siri_start_refused() {
    let (client, log) = connect_with(Log {
        siri_start: SiriStartAnswer::Refuse,
        ..Log::default()
    })
    .await;
    let options = companion::SiriOptions::default();
    let mut siri = client.start_siri(&options).await.unwrap();
    // Kept: the answer cannot have come, because the background task has
    // not run since `_siriStart` was queued.
    for _ in 0..2 {
        siri.send(&[1]).await.unwrap();
    }
    settle(&client).await;
    for _ in 0..5 {
        let err = siri.send(&[2]).await.unwrap_err();
        assert!(is_siri_refusal(&err), "{err}");
    }
    #[cfg(feature = "opus")]
    {
        let err = siri.push_pcm(&[0; 1600]).await.unwrap_err();
        assert!(is_siri_refusal(&err), "{err}");
    }
    assert!(!siri.ended());
    assert_eq!(
        format!("{siri:?}"),
        "Siri { packets: 0, kept: 0, held: true, ended: false, ptt_flags: false, .. }"
    );
    let err = siri.finish().await.unwrap_err();
    assert!(is_siri_refusal(&err), "{err}");
    settle(&client).await;
    // No audio. The start was sent, so `_siriStop` is sent too.
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop"]
    );
    // The next start works.
    log.lock().unwrap().siri_start = SiriStartAnswer::Accept;
    let mut siri = client.start_siri(&options).await.unwrap();
    siri.send(&[3]).await.unwrap();
    siri.finish().await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri[5..],
        ["click", "down", "start", "1", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// An error answer to `_siriStart` that comes while `finish` waits for the
/// answer to the key up is returned by `finish`.
#[tokio::test]
async fn siri_start_refused_during_release() {
    let (client, log) = connect_with(Log {
        siri_start: SiriStartAnswer::RefuseAtKeyUp,
        ..Log::default()
    })
    .await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    siri.send(&[1]).await.unwrap();
    let err = siri.finish().await.unwrap_err();
    assert!(is_siri_refusal(&err), "{err}");
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "1", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A start error comes before the `Ok` of an ended session: after a refused
/// start and a Menu press, `finish` fails with the start error.
#[tokio::test]
async fn siri_start_refused_then_menu() {
    let (client, log) = connect_with(Log {
        siri_start: SiriStartAnswer::Refuse,
        ..Log::default()
    })
    .await;
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // Sends `_siriStop`. The refusal is read by `finish`.
    client.press(HidCommand::Menu).await.unwrap();
    assert!(siri.ended());
    let err = siri.finish().await.unwrap_err();
    assert!(is_siri_refusal(&err), "{err}");
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "stop", "menu", "up"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// Without an answer to `_siriStart` within the timeout, `finish` releases
/// Siri and fails with `NoAnswer`.
#[tokio::test]
async fn siri_start_without_answer() {
    let log = Log {
        siri_start: SiriStartAnswer::Silent,
        ..Log::default()
    };
    let (client, log) = connect_short(log, 0).await;
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // Kept: before the time limit, the start is not an error. `finish` does
    // not send it after the start failed.
    siri.send(&[1]).await.unwrap();
    // A delay on purpose: past the time limit of `_siriStart`.
    tokio::time::sleep(Duration::from_millis(150)).await;
    let err = siri.finish().await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_siriStart")), "{err}");
    assert!(!err.is_not_sent());
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop"]
    );
    assert!(client.is_connected());
    drop(client);
    log.assert_closes(1).await;
}

/// A `_siriStart` without an answer counts as a silent timeout.
#[tokio::test]
async fn siri_start_without_answer_is_a_silent_timeout() {
    let log = Log {
        siri_start: SiriStartAnswer::Silent,
        ..Log::default()
    };
    let (client, log) = connect_short(log, 1).await;
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // Before the time limit, the start is not an error.
    siri.send(&[1]).await.unwrap();
    // A delay on purpose: past the time limit of `_siriStart`.
    tokio::time::sleep(Duration::from_millis(150)).await;
    for _ in 0..2 {
        let err = siri.send(&[1]).await.unwrap_err();
        assert!(matches!(err, Error::NoAnswer("_siriStart")), "{err}");
    }
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    drop(siri);
    log.assert_closes(1).await;
}

/// An answer to `_siriStart` that is read only after the time limit still
/// counts as an answer.
#[tokio::test]
async fn siri_start_answer_read_after_time_limit() {
    let (client, log) = connect_short(Log::default(), 0).await;
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // A delay on purpose: past the time limit of `_siriStart`.
    tokio::time::sleep(Duration::from_millis(150)).await;
    siri.send(&[1]).await.unwrap();
    siri.finish().await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "1", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A `_siriStart` that is still in the outbox at its time limit was not
/// sent: `send` and `finish` fail with `SendTimeout`, the key up is sent, and
/// no `_siriStop`.
#[tokio::test]
async fn siri_start_not_written() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let options = companion::SiriOptions::default();
    let mut start = Box::pin(client.start_siri(&options));
    // Queues the click and the press of the Siri key.
    assert!(poll_once(start.as_mut()).is_none());
    // Both answers come before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    // Queues `_siriStart`, which stays in the outbox.
    let mut siri = start.await.unwrap();
    // A delay on purpose: past the time limit of `_siriStart`.
    tokio::time::sleep(Duration::from_millis(150)).await;
    let err = siri.send(&[1]).await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_siriStart")), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    let err = siri.finish().await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_siriStart")), "{err}");
    settle(&client).await;
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "up"]);
    // The next start works.
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[3..],
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// `finish` before the time limit of a `_siriStart` that is still in the
/// outbox: the key up is not sent in time and is sent later, and no
/// `_siriStop` is sent for the start that was not sent.
#[tokio::test]
async fn siri_finish_before_start_not_written() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let options = companion::SiriOptions::default();
    let mut start = Box::pin(client.start_siri(&options));
    // Queues the click and the press of the Siri key.
    assert!(poll_once(start.as_mut()).is_none());
    // Both answers come before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    // Queues `_siriStart`, which stays in the outbox.
    let siri = start.await.unwrap();
    let before = tokio::time::Instant::now();
    // The error of the key up, which is the first release message.
    let err = siri.finish().await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    // The time limit of the key up only: no `_siriStop` is queued for the
    // start that was not sent, so `finish` does not wait for one.
    let elapsed = before.elapsed();
    let limit = Duration::from_millis(100);
    assert!(elapsed >= limit && elapsed < limit * 2, "{elapsed:?}");
    unblock_writes(&blocked);
    settle(&client).await;
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "up"]);
    // The next start works.
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[3..],
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// When `_siriStart` does not fit in the outbox, `start_siri` fails and the
/// key release is queued.
#[tokio::test]
async fn siri_start_not_queued_releases_key() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let options = companion::SiriOptions::default();
    let mut start = Box::pin(client.start_siri(&options));
    // Queues the click and the press of the Siri key.
    assert!(poll_once(start.as_mut()).is_none());
    // Both answers come before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = start.await.err().unwrap();
    assert!(matches!(err, Error::QueueFull), "{err}");
    unblock_writes(&blocked);
    // Not `settle`: its request does not fit while the outbox is full.
    log.wait(|l| l.siri.len() >= 3).await;
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "up"]);
    // The next start works.
    settle_full(&client).await;
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[3..],
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// On a closed connection, `send` and `finish` fail with `Closed`, also when
/// the answer to `_siriStart` has not come.
#[tokio::test]
async fn siri_closed_before_start_answer() {
    let (client, log) = connect_with(Log {
        siri_start: SiriStartAnswer::Silent,
        ..Log::default()
    })
    .await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    client.close().await.unwrap();
    let err = siri.send(&[1]).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    let err = siri.finish().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "start"]);
}

/// A `Siri` that is dropped before the answer to `_siriStart` came sends
/// the key up and `_siriStop`.
#[tokio::test]
async fn siri_dropped_before_start_answer() {
    let (client, log) = connect_with(Log {
        siri_start: SiriStartAnswer::Silent,
        ..Log::default()
    })
    .await;
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    drop(siri);
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// When the outbox is full, `start_siri` queues nothing: no Siri key
/// message and no release.
#[tokio::test]
async fn siri_key_not_queued_sends_nothing() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let options = companion::SiriOptions::default();
    let err = client.start_siri(&options).await.err().unwrap();
    assert!(matches!(err, Error::QueueFull), "{err}");
    unblock_writes(&blocked);
    settle_full(&client).await;
    {
        let log = log.lock().unwrap();
        assert!(log.hid.is_empty(), "{:?}", log.hid);
        assert!(log.siri.is_empty(), "{:?}", log.siri);
    }
    // The next start works.
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// Siri key messages that are still in the outbox when the connection
/// closes were not sent: the start fails with `Closed`.
#[tokio::test]
async fn siri_key_queued_at_close_is_not_sent() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    block_writes(&client, &blocked).await;
    let options = companion::SiriOptions::default();
    // `biased` polls the start first, and its first poll queues the click
    // and the press.
    let start = client.start_siri(&options);
    let fail = async {
        fail_writes(&blocked);
    };
    let both = async { tokio::join!(biased; start, fail) };
    let (result, ()) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    let err = result.err().unwrap();
    assert!(matches!(err, Error::Closed), "{err}");
    assert!(err.is_not_sent());
    assert!(!client.is_connected());
    // Only writes fail, so the task still closes gracefully.
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().siri, Vec::<String>::new());
}

/// A refused click or press of the Siri key fails the start with that
/// error. No `_siriStart` is sent, and the key release is queued.
#[tokio::test]
async fn siri_key_refused_releases_key() {
    // `_hBtS` of the refused message: the click, then the press.
    for state in [0, 1] {
        let (client, log) = connect_with(Log {
            siri_key_error: Some(state),
            ..Log::default()
        })
        .await;
        let options = companion::SiriOptions::default();
        let err = client.start_siri(&options).await.err().unwrap();
        assert!(is_siri_refusal(&err), "{state}: {err}");
        settle(&client).await;
        assert_eq!(log.lock().unwrap().siri, ["click", "down", "up"], "{state}");
        // The next start works.
        log.lock().unwrap().siri_key_error = None;
        drop(client.start_siri(&options).await.unwrap());
        settle(&client).await;
        assert_eq!(
            log.lock().unwrap().siri[3..],
            ["click", "down", "start", "up", "stop"],
            "{state}"
        );
        drop(client);
        log.assert_closes(1).await;
    }
}

/// A device that answers neither the click nor the press of the Siri key:
/// the start fails with `NoAnswer`, sends no `_siriStart`, and queues the key
/// release. The two requests count as one silent timeout.
#[tokio::test]
async fn siri_key_without_answer() {
    let log = Log {
        siri_key_silent: true,
        ..Log::default()
    };
    let (client, log) = connect_short(log, 2).await;
    pause_clock();
    let options = companion::SiriOptions::default();
    let start_fails = || async {
        let start = client.start_siri(&options);
        let result = tokio::time::timeout(WAIT_LIMIT, start).await.unwrap();
        let err = result.err().unwrap();
        assert!(matches!(err, Error::NoAnswer("_hidC")), "{err}");
        assert!(!err.is_not_sent());
    };
    // One failed start is one of the two silent timeouts that close.
    start_fails().await;
    log.wait(|l| l.siri.len() >= 3).await;
    // A wait for a close that must not come. The paused clock moves only
    // when all tasks wait, so the task has handled the timeout and has read
    // the answer to the key up when this sleep ends.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(client.is_connected());
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "up"]);
    // The next start works.
    log.lock().unwrap().siri_key_silent = false;
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[3..],
        ["click", "down", "start", "up", "stop"]
    );
    // Two failed starts, one after the other, are two silent timeouts.
    log.lock().unwrap().siri_key_silent = true;
    start_fails().await;
    log.wait(|l| l.siri.len() >= 11).await;
    // As above.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(client.is_connected());
    assert_eq!(log.lock().unwrap().siri[8..], ["click", "down", "up"]);
    start_fails().await;
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    log.assert_closes(1).await;
}

/// A refused key up or `_siriStop` fails `finish` with that error. Both
/// release messages are sent.
#[tokio::test]
async fn siri_release_refused() {
    // The key up is refused, then `_siriStop`.
    for key_up in [true, false] {
        let (client, log) = connect_with(Log {
            siri_key_error: key_up.then_some(2),
            siri_stop_error: !key_up,
            ..Log::default()
        })
        .await;
        let mut siri = client
            .start_siri(&companion::SiriOptions::default())
            .await
            .unwrap();
        siri.send(&[1]).await.unwrap();
        let err = siri.finish().await.unwrap_err();
        assert!(is_siri_refusal(&err), "{key_up}: {err}");
        settle(&client).await;
        assert_eq!(
            log.lock().unwrap().siri,
            ["click", "down", "start", "1", "up", "stop"],
            "{key_up}"
        );
        drop(client);
        log.assert_closes(1).await;
    }
}

/// A `start_siri` whose future is dropped while it waits for the answers to
/// the key messages queues the key release.
#[tokio::test]
async fn siri_start_dropped_releases_key() {
    let (client, log) = connect().await;
    let options = companion::SiriOptions::default();
    let mut start = Box::pin(client.start_siri(&options));
    // Queues the click and the press of the Siri key.
    assert!(poll_once(start.as_mut()).is_none());
    drop(start);
    settle(&client).await;
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "up"]);
    // The next start works.
    drop(client.start_siri(&options).await.unwrap());
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[3..],
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// `finish` with a full outbox fails with `QueueFull`, does not send the
/// rest of the audio, and still releases Siri.
#[tokio::test]
async fn siri_finish_with_full_outbox_releases() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // The answer to `_siriStart` comes before the writes are blocked.
    settle(&client).await;
    for _ in 0..2 {
        siri.send(&[1]).await.unwrap();
    }
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = siri.finish().await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    unblock_writes(&blocked);
    // Not `settle`: its request does not fit while the outbox is full.
    log.wait(|l| l.siri.len() >= 5).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A Menu press ends the Siri session: `_siriStop` is sent before the Menu
/// key, `ended` is true, later audio is not sent, and `finish` sends only
/// the key up and returns `Ok`.
#[tokio::test]
async fn menu_ends_siri() {
    let (client, log) = connect().await;
    let options = companion::SiriOptions::default();
    // Without a `Siri`, only the key is sent.
    client.press(HidCommand::Menu).await.unwrap();
    let mut siri = client.start_siri(&options).await.unwrap();
    // A Menu release does not end the session.
    client
        .button(HidCommand::Menu, ButtonState::Up)
        .await
        .unwrap();
    assert!(!siri.ended());
    // Before the first audio.
    client.press(HidCommand::Menu).await.unwrap();
    assert!(siri.ended());
    siri.send(&[1]).await.unwrap(); // Not sent.
    assert_eq!(
        format!("{siri:?}"),
        "Siri { packets: 0, kept: 0, held: true, ended: true, ptt_flags: false, .. }"
    );
    // Not `SiriNoAudio`: the session ended before.
    siri.finish().await.unwrap();
    // After the release: no second `_siriStop`.
    client.press(HidCommand::Menu).await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri,
        [
            "menu", "click", "down", "start", "stop", "menu", "up", "menu"
        ]
    );

    // After audio was sent.
    let mut siri = client.start_siri(&options).await.unwrap();
    for _ in 0..5 {
        siri.send(&[1]).await.unwrap();
    }
    assert!(!siri.ended());
    client.press(HidCommand::Menu).await.unwrap();
    assert!(siri.ended());
    siri.send(&[1]).await.unwrap(); // Not sent.
    siri.finish().await.unwrap();
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri[8..],
        ["click", "down", "start", "1+1+1+1+1", "stop", "menu", "up"]
    );

    // Ended by a Menu press and then dropped: only the key up is queued.
    let siri = client.start_siri(&options).await.unwrap();
    client.press(HidCommand::Menu).await.unwrap();
    drop(siri);
    // After a drop and after a `finish` that sent `_siriStop`, a Menu press
    // sends no second one.
    drop(client.start_siri(&options).await.unwrap());
    client.press(HidCommand::Menu).await.unwrap();
    let mut siri = client.start_siri(&options).await.unwrap();
    siri.send(&[1]).await.unwrap();
    siri.finish().await.unwrap();
    client.press(HidCommand::Menu).await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri[15..],
        [
            "click", "down", "start", "stop", "menu", "up", "click", "down", "start", "up", "stop",
            "menu", "click", "down", "start", "1", "up", "stop", "menu"
        ]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A Menu press from another task while `finish` waits for the answer to
/// the key up: `_siriStop` is sent once, by the Menu press.
#[tokio::test]
async fn menu_during_finish_sends_one_stop() {
    let (client, log) = connect().await;
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    let mut finish = Box::pin(siri.finish());
    // Queues the key up and waits for its answer.
    assert!(poll_once(finish.as_mut()).is_none());
    client.press(HidCommand::Menu).await.unwrap();
    // Not `SiriNoAudio`: `finish` sees that the session ended.
    finish.await.unwrap();
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop", "menu"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A Menu press after an endpoint ends the session as one before it does:
/// `_siriStop` is sent once, before the Menu key, and `finish` sends only the
/// key up.
#[tokio::test]
async fn menu_after_endpoint_sends_one_stop() {
    let (client, log) = connect().await;
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for size in [99, 1, 1, 1, 1] {
        siri.send(&vec![0; size]).await.unwrap();
    }
    endpoints_answered(&log, 1).await;
    assert!(!siri.ended());
    client.press(HidCommand::Menu).await.unwrap();
    assert!(siri.ended());
    siri.send(&[1]).await.unwrap(); // Not sent.
    siri.finish().await.unwrap();
    settle(&client).await;
    assert_eq!(
        log.lock().unwrap().siri,
        [
            "click",
            "down",
            "start",
            "99+1+1+1+1",
            "endpoint reply",
            "stop",
            "menu",
            "up"
        ]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A Menu press that does not fit in the outbox still ends the Siri session:
/// `_siriStop` skips the outbox size limit, and no Menu key is sent.
#[tokio::test]
async fn menu_not_queued_still_ends_siri() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // The answer to `_siriStart` comes before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = client.press(HidCommand::Menu).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(siri.ended());
    unblock_writes(&blocked);
    // Not `settle`: its request does not fit while the outbox is full.
    log.wait(|l| l.siri.len() >= 4).await;
    settle_full(&client).await;
    siri.finish().await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "stop", "up"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// `send` read that `_siriStart` was not sent before the Menu press: the
/// Menu key sends no `_siriStop`, `ended` stays false, and the drop of the
/// `Siri` sends none either.
#[tokio::test]
async fn menu_after_start_not_sent_sends_no_stop() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let options = companion::SiriOptions::default();
    let mut start = Box::pin(client.start_siri(&options));
    // Queues the click and the press of the Siri key.
    assert!(poll_once(start.as_mut()).is_none());
    // Both answers come before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    // Queues `_siriStart`, which stays in the outbox.
    let mut siri = start.await.unwrap();
    // A delay on purpose: past the time limit of `_siriStart`.
    tokio::time::sleep(Duration::from_millis(150)).await;
    let err = siri.send(&[1]).await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_siriStart")), "{err}");
    unblock_writes(&blocked);
    client.press(HidCommand::Menu).await.unwrap();
    assert!(!siri.ended());
    drop(siri);
    settle(&client).await;
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "menu", "up"]);
    drop(client);
    log.assert_closes(1).await;
}

/// A Menu press while `_siriStart` is still in the outbox, before the
/// `Siri` read that it was not sent: the `_siriStop` of the Menu key stays
/// queued, and `finish` after the time limit of `_siriStart` removes the
/// start and sends only the key up. The device then gets one `_siriStop`,
/// the key up, and no `_siriStart`.
#[tokio::test]
async fn menu_before_start_error_read_sends_one_stop() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    let options = companion::SiriOptions::default();
    let mut start = Box::pin(client.start_siri(&options));
    // Queues the click and the press of the Siri key.
    assert!(poll_once(start.as_mut()).is_none());
    // Both answers come before the writes are blocked.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    // Queues `_siriStart`, which stays in the outbox.
    let siri = start.await.unwrap();
    // Queues `_siriStop`. The Menu key is not sent in time, so it is
    // removed, and no Menu release is sent.
    let err = client.press(HidCommand::Menu).await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    assert!(siri.ended());
    // A delay on purpose: past the time limit of `_siriStart`.
    tokio::time::sleep(Duration::from_millis(150)).await;
    // The key up is not sent in time either; it is sent later.
    let err = siri.finish().await.unwrap_err();
    assert!(err.is_not_sent(), "{err}");
    // The release error comes first, not the start error.
    assert!(matches!(err, Error::SendTimeout("_hidC")), "{err}");
    unblock_writes(&blocked);
    settle(&client).await;
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "stop", "up"]);
    drop(client);
    log.assert_closes(1).await;
}

/// While the device is asleep, `start_siri` clicks, presses and releases the
/// Siri key, sends no `_siriStart`, and fails with `SiriAsleep`.
#[tokio::test]
async fn siri_asleep() {
    let (client, log) = connect_with(Log {
        attention: Some(1),
        ..Log::default()
    })
    .await;
    assert_eq!(client.last_power_state(), AttentionState::Asleep);
    let options = companion::SiriOptions::default();
    let err = client.start_siri(&options).await.err().unwrap();
    assert!(matches!(err, Error::SiriAsleep), "{err}");
    assert!(!err.is_not_sent());
    assert!(!err.is_transient());
    settle(&client).await;
    assert_eq!(log.lock().unwrap().siri, ["click", "down", "up"]);
    assert_eq!(log.lock().unwrap().hid, [(10, 0), (10, 1), (10, 2)]);

    // An error of a key message is returned in place of `SiriAsleep`: of
    // the press, then of the key up.
    for (state, from) in [(1, 3), (2, 6)] {
        log.lock().unwrap().siri_key_error = Some(state);
        let err = client.start_siri(&options).await.err().unwrap();
        assert!(is_siri_refusal(&err), "{state}: {err}");
        settle(&client).await;
        assert_eq!(
            log.lock().unwrap().siri[from..],
            ["click", "down", "up"],
            "{state}"
        );
    }
    log.lock().unwrap().siri_key_error = None;

    // After the device reports awake, Siri starts.
    client.request(&SendSystemStatus(3)).await.unwrap();
    let siri = client.start_siri(&options).await.unwrap();
    assert!(matches!(siri.finish().await, Err(Error::SiriNoAudio)));
    assert_eq!(
        log.lock().unwrap().siri[9..],
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// With an unknown power state, Siri starts.
#[tokio::test]
async fn siri_starts_with_unknown_power_state() {
    let (client, log) = connect_with(Log {
        status_event: Some(0),
        ..Log::default()
    })
    .await;
    assert_eq!(client.last_power_state(), AttentionState::Unknown);
    let siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    assert!(matches!(siri.finish().await, Err(Error::SiriNoAudio)));
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "up", "stop"]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// `set_gain` gives the level of the events of packets from `send`. Values
/// outside 0.0 to 1.0 are limited, and NaN counts as 1.0.
#[tokio::test]
async fn siri_gain() {
    let (client, log) = connect().await;
    // The events are sent no faster than real time.
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for gain in [None, Some(0.25), Some(f32::NAN), Some(-1.0), Some(2.0)] {
        if let Some(gain) = gain {
            siri.set_gain(gain);
        }
        for _ in 0..5 {
            siri.send(&[1]).await.unwrap();
        }
    }
    // The level of the time when the event is sent.
    siri.send(&[1]).await.unwrap();
    siri.set_gain(0.5);
    siri.finish().await.unwrap();
    drop(client);
    log.assert_closes(1).await;
    assert_eq!(
        log.lock().unwrap().siri_levels,
        [1.0, 0.25, 1.0, 0.0, 1.0, 0.5]
    );
}

/// The level of an event from `push_pcm` is the root mean square of its
/// samples, where 1.0 is full scale. The silence that fills the last frame
/// counts.
#[cfg(feature = "opus")]
#[tokio::test]
async fn siri_pcm_levels() {
    let (client, log) = connect().await;
    // The events are sent no faster than real time.
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    // The gain is only for packets from `send`.
    siri.set_gain(0.75);
    // Silence, full scale and half of full scale: one event of 5 packets each.
    for sample in [0, i16::MIN, 16_384] {
        siri.push_pcm(&[sample; 1600]).await.unwrap();
    }
    // Half a frame at half of full scale. `finish` fills the frame.
    siri.push_pcm(&[16_384; 160]).await.unwrap();
    siri.finish().await.unwrap();
    drop(client);
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    let packets: Vec<usize> = log.siri[3..7]
        .iter()
        .map(|event| event.split('+').count())
        .collect();
    assert_eq!(packets, [5, 5, 5, 1]);
    assert_eq!(log.siri_levels[..3], [0.0, 1.0, 0.5]);
    // The root mean square of 160 samples of 0.5 and 160 samples of 0.0.
    let expected = 0.5 / std::f64::consts::SQRT_2;
    let level = log.siri_levels[3];
    assert!((level - expected).abs() < 1e-6, "{level}");
    assert_eq!(log.siri_levels.len(), 4);
}

/// Packets from `send` and audio from `push_pcm` in one `Siri`: every packet
/// is sent, and an event with a packet from `send` gets the gain.
#[cfg(feature = "opus")]
#[tokio::test]
async fn siri_send_then_pcm() {
    let (client, log) = connect().await;
    // The events are sent no faster than real time.
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    for _ in 0..2 {
        siri.send(&[1]).await.unwrap();
    }
    siri.push_pcm(&[16_384; 1600]).await.unwrap();
    siri.finish().await.unwrap();
    drop(client);
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    assert_eq!(log.siri.len(), 7, "{:?}", log.siri);
    assert!(log.siri[3].starts_with("1+1+"), "{:?}", log.siri);
    assert_eq!(log.siri[3].split('+').count(), 5);
    assert_eq!(log.siri[4].split('+').count(), 2);
    assert_eq!(log.siri_levels, [1.0, 0.5]);
}

/// `push_pcm` keeps the packets and their levels in buffers that grow only
/// for the first event, so a push that sends no event allocates nothing.
/// The counter is per thread.
#[cfg(feature = "opus")]
#[tokio::test]
async fn siri_push_pcm_allocations() {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use allocation_counter::measure;

    let (client, log) = connect().await;
    // The events are sent no faster than real time.
    pause_clock();
    let mut siri = client
        .start_siri(&companion::SiriOptions::default())
        .await
        .unwrap();
    let kept = |siri: &companion::Siri| -> usize {
        let text = format!("{siri:?}");
        let rest = &text[text.find("kept: ").unwrap() + "kept: ".len()..];
        rest[..rest.find(',').unwrap()].parse().unwrap()
    };
    // One frame of 320 samples of noise, each sample shifted right by
    // `shift`, so each shift has its own level.
    let noise = |shift: u32| -> Vec<i16> {
        let mut seed = 1u32;
        (0..320)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                ((seed >> 16) as i16) >> shift
            })
            .collect()
    };
    // The first event starts the encoder and sizes the buffers. It is the
    // loudest one.
    let pcm = noise(0);
    for _ in 0..5 {
        siri.push_pcm(&pcm).await.unwrap();
    }
    assert_eq!(kept(&siri), 0);
    for (shift, event) in (1..=4).zip(1..) {
        let pcm = noise(shift);
        for count in 1..=4 {
            let info = measure(|| {
                let push = pin!(siri.push_pcm(&pcm));
                // Fewer than 5 packets are kept: nothing waits.
                let poll = push.poll(&mut Context::from_waker(Waker::noop()));
                assert!(matches!(poll, Poll::Ready(Ok(()))));
            });
            assert_eq!(kept(&siri), count);
            assert_eq!(info.count_total, 0, "push_pcm allocated {info:?}");
        }
        // Sends an event with the 5 kept packets.
        siri.push_pcm(&pcm).await.unwrap();
        assert_eq!(kept(&siri), 0);
        log.wait(|l| l.siri_levels.len() > event).await;
        // The level is measured from the samples of this event.
        let levels = log.lock().unwrap().siri_levels.clone();
        assert!(levels[event] < levels[event - 1], "{levels:?}");
    }
    siri.finish().await.unwrap();
    drop(client);
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    assert_eq!(log.siri.len(), 10, "{:?}", log.siri);
    assert!(log.siri[3..8].iter().all(|e| e.split('+').count() == 5));
}

/// Over Companion, `ratv::Siri::send` keeps the packet in buffers that grow
/// only for the first event, so a send that sends no event allocates
/// nothing. The counter is per thread.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_siri_send_allocations() {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use allocation_counter::measure;
    use ratv::{AppleTv, Endpoints, Siri};

    let (creds, controller) = pair().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Fake::default();
    let device_log = log.clone();
    spawn_fake(&log, async move {
        let (tcp, _) = listener.accept().await.unwrap();
        device_session(tcp, controller, device_log).await;
    });
    let endpoints = Endpoints::new(Some(addr), None);
    let tv = AppleTv::connect(&endpoints, &creds, &options())
        .await
        .unwrap();
    let mut siri = tv.start_siri().await.unwrap();
    assert!(matches!(siri, Siri::Companion(_)));
    let kept = |siri: &Siri| -> usize {
        let text = format!("{siri:?}");
        let rest = &text[text.find("kept: ").unwrap() + "kept: ".len()..];
        rest[..rest.find(',').unwrap()].parse().unwrap()
    };
    let packet = [7u8; 40];
    // The first event sizes the buffers.
    for _ in 0..5 {
        siri.send(&packet).await.unwrap();
    }
    assert_eq!(kept(&siri), 0);
    for _ in 0..10 {
        for count in 1..=4 {
            let info = measure(|| {
                let send = pin!(siri.send(&packet));
                // Fewer than 5 packets are kept: nothing waits.
                let poll = send.poll(&mut Context::from_waker(Waker::noop()));
                assert!(matches!(poll, Poll::Ready(Ok(()))));
            });
            assert_eq!(kept(&siri), count);
            assert_eq!(info.count_total, 0, "send allocated {info:?}");
        }
        // Sends an event with the 5 kept packets.
        siri.send(&packet).await.unwrap();
        assert_eq!(kept(&siri), 0);
    }
    siri.finish().await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    assert_eq!(log.siri.len(), 16, "{:?}", log.siri);
    assert!(log.siri[3..14].iter().all(|e| e == "40+40+40+40+40"));
}

#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_siri_uses_companion() {
    use ratv::{AppleTv, Endpoints, Key, Siri};

    let (creds, controller) = pair().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Fake::default();
    let device_log = log.clone();
    spawn_fake(&log, async move {
        let (tcp, _) = listener.accept().await.unwrap();
        device_session(tcp, controller, device_log).await;
    });
    let endpoints = Endpoints::new(Some(addr), None);
    let tv = AppleTv::connect(&endpoints, &creds, &options())
        .await
        .unwrap();
    // Without MRP, now playing comes from Companion.
    let np = tv.now_playing().borrow().clone();
    assert_eq!(np.title.as_deref(), Some("Nocturne"));
    assert_eq!(np.state, Some(ratv::mrp::PlaybackState::Playing));
    assert_eq!(np.elapsed, Some(12.0));
    assert_eq!(np.artwork_data.as_deref(), Some(&b"jpeg"[..]));
    let mut siri = tv.start_siri().await.unwrap();
    assert!(matches!(siri, Siri::Companion(_)));
    let shared: &Siri = &siri;
    assert!(!shared.ended());
    siri.set_gain(0.25);
    siri.send(&b"Hey"[..]).await.unwrap();
    // Counts and flags, no audio.
    assert_eq!(
        format!("{siri:?}"),
        "Companion(Siri { packets: 0, kept: 1, held: true, ended: false, ptt_flags: false, .. })"
    );
    siri.finish().await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri,
        ["click", "down", "start", "3", "up", "stop"]
    );
    // The level of `set_gain`.
    assert_eq!(log.lock().unwrap().siri_levels, [0.25]);
    // A Menu key over Companion ends the session.
    let siri = tv.start_siri().await.unwrap();
    tv.press(Key::Menu).await.unwrap();
    assert!(siri.ended());
    siri.finish().await.unwrap();
    assert_eq!(
        log.lock().unwrap().siri[6..],
        ["click", "down", "start", "stop", "menu", "up"]
    );
    assert_eq!(tv.siri_enabled(), Some(true));
    assert_eq!(tv.guide_supported(), Some(true));
    assert_eq!(tv.media_controls(), Some(MediaControlFlags(0x103)));
    assert_eq!(tv.power_state().await.unwrap(), AttentionState::Awake);
    assert!(tv.now_playing_known());
    // The argument is checked before the protocol.
    for (err, field) in [
        (tv.seek(f64::NAN).await.unwrap_err(), Argument::Position),
        (
            tv.set_playback_rate(f32::NAN).await.unwrap_err(),
            Argument::Rate,
        ),
        (
            tv.set_rating(f32::INFINITY).await.unwrap_err(),
            Argument::Rating,
        ),
    ] {
        assert!(
            matches!(err, Error::InvalidArgument(f) if f == field),
            "{err}"
        );
    }
    // Not the last value of a closed connection.
    tv.close().await.unwrap();
    assert_eq!(tv.siri_enabled(), None);
    assert_eq!(tv.guide_supported(), None);
    assert_eq!(tv.media_controls(), None);
    log.assert_closes(1).await;
}

/// Without now playing data, the wait ends when the only protocol closes.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_now_playing_wait_ends_on_close() {
    use ratv::{AppleTv, Endpoints};

    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        no_now_playing: true,
        ..Log::default()
    });
    let endpoints = Endpoints::new(Some(listen(controller, log.clone()).await), None);
    let tv = AppleTv::connect(&endpoints, &creds, &no_now_playing_options())
        .await
        .unwrap();
    assert!(!tv.now_playing_known());
    let close = async {
        tv.close().await.unwrap();
    };
    let wait = tokio::time::timeout(
        WAIT_LIMIT,
        tv.wait_now_playing_known(Duration::from_secs(30)),
    );
    // `biased` polls `wait` first, so it waits before the close starts.
    let (known, ()) = tokio::join!(biased; wait, close);
    assert!(!known.unwrap());
    log.assert_closes(1).await;
}

/// Options for a device that does not answer the now playing fetch. The
/// connect skips the fetch after the stall limit, so it is short.
fn no_now_playing_options() -> ClientOptions {
    let mut options = options();
    options.stall_timeout = Some(Duration::from_millis(300));
    options
}

/// Without now playing data, the wait ends at the limit and the protocol stays open.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_now_playing_wait_ends_at_limit() {
    use ratv::{AppleTv, Endpoints, Protocol};

    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        no_now_playing: true,
        ..Log::default()
    });
    let endpoints = Endpoints::new(Some(listen(controller, log.clone()).await), None);
    let tv = AppleTv::connect(&endpoints, &creds, &no_now_playing_options())
        .await
        .unwrap();
    assert!(!tv.wait_now_playing_known(Duration::from_millis(50)).await);
    assert!(tv.is_open(Protocol::Companion));
    tv.close().await.unwrap();
    log.assert_closes(1).await;
}

/// The wait ends when the first now playing event that can be read comes.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_now_playing_wait_ends_on_data() {
    use ratv::{AppleTv, Endpoints};

    // An empty first event makes the value known too.
    for title in [None, Some("Nocturne")] {
        let (creds, controller) = pair().await;
        let log = Fake::new(Log {
            late_now_playing: true,
            late_title: title.is_some(),
            ..Log::default()
        });
        let endpoints = Endpoints::new(Some(listen(controller, log.clone()).await), None);
        let tv = AppleTv::connect(&endpoints, &creds, &options())
            .await
            .unwrap();
        assert!(!tv.now_playing_known());
        let np = tv.now_playing();
        assert_eq!(np.borrow().title, None);
        let (known, accounts) = tokio::join!(tv.wait_now_playing_known(WAIT_LIMIT), tv.accounts());
        accounts.unwrap();
        assert!(known);
        // The merged value holds the data once it is known.
        assert_eq!(np.borrow().title.as_deref(), title);
        tv.close().await.unwrap();
        log.assert_closes(1).await;
    }
}

/// Without MRP, `AppleTv::wait_for_state` returns at once.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_wait_for_state_without_mrp_returns() {
    use ratv::AppleTv;

    let (client, log) = connect_with(Log::default()).await;
    let mut options = options();
    // Longer than the limit of the wait below, so that a wait for the
    // command list fails the test.
    options.state_wait = WAIT_LIMIT * 2;
    let tv = AppleTv::from_clients(Some(client), None, &options).unwrap();
    tokio::time::timeout(WAIT_LIMIT, tv.wait_for_state())
        .await
        .unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A fetch answer of a refresh does not make now playing known. A now
/// playing event does, also an empty one.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_refresh_answer_alone_is_not_known() {
    use ratv::AppleTv;

    let (client, log) = connect_with(Log {
        fail_now_playing: true,
        ..Log::default()
    })
    .await;
    let tv = AppleTv::from_clients(Some(client), None, &options()).unwrap();
    assert!(!tv.now_playing_known());
    {
        let mut l = log.lock().unwrap();
        l.fail_now_playing = false;
        l.silent_now_playing = true;
    }
    tv.refresh().await.unwrap();
    assert_eq!(log.lock().unwrap().now_playing_fetches, 2);
    assert!(!tv.wait_now_playing_known(Duration::from_millis(100)).await);
    // The fake sends an empty event before the accounts answer.
    log.lock().unwrap().late_now_playing = true;
    let (known, accounts) = tokio::join!(tv.wait_now_playing_known(WAIT_LIMIT), tv.accounts());
    accounts.unwrap();
    assert!(known);
    assert_eq!(tv.now_playing().borrow().title, None);
    tv.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A handle from a Companion client that was connected on its own.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_from_companion_client() {
    use ratv::{AppleTv, Protocol};

    let (client, log) = connect().await;
    let tv = AppleTv::from_clients(Some(client), None, &options()).unwrap();
    assert!(tv.is_open(Protocol::Companion));
    assert!(!tv.is_open(Protocol::Mrp));
    let err = tv.seek(1.0).await.unwrap_err();
    assert!(matches!(err, Error::NotConnected(Protocol::Mrp)), "{err}");
    assert_eq!(tv.power_state().await.unwrap(), AttentionState::Awake);
    let mut np = tv.now_playing();
    assert_eq!(np.borrow().title.as_deref(), Some("Nocturne"));
    assert_eq!(np.borrow().state, Some(ratv::mrp::PlaybackState::Playing));
    // Without an MRP client, only Companion is asked.
    let fetches = log.lock().unwrap().now_playing_fetches;
    assert_eq!(log.lock().unwrap().seen.media_fetches.len(), 1);
    log.lock().unwrap().paused = true;
    tv.refresh().await.unwrap();
    assert_eq!(log.lock().unwrap().seen.media_fetches.len(), 2);
    assert_eq!(log.lock().unwrap().now_playing_fetches, fetches + 1);
    // The merged value gets the answer shortly after.
    let paused = np.wait_for(|n| n.state == Some(ratv::mrp::PlaybackState::Paused));
    tokio::time::timeout(WAIT_LIMIT, paused)
        .await
        .unwrap()
        .unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Companion-only handle on a fake device with these settings. Waits until
/// the merged now playing holds the device data.
#[cfg(feature = "mrp")]
async fn apple_tv_with(log: Log) -> (ratv::AppleTv, Fake) {
    let (client, log) = connect_with(log).await;
    let tv = ratv::AppleTv::from_clients(Some(client), None, &options()).unwrap();
    assert!(tv.wait_now_playing_known(WAIT_LIMIT).await);
    (tv, log)
}

/// In the screensaver, `play_pause` wakes the device with Menu and resumes
/// paused playback as `play` does. The next call toggles, also before the
/// device sends the awake event.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn play_pause_in_screensaver_resumes_paused() {
    let (tv, log) = apple_tv_with(Log {
        attention: Some(2),
        paused: true,
        ..Log::default()
    })
    .await;
    assert_eq!(
        tv.now_playing().borrow().state,
        Some(ratv::mrp::PlaybackState::Paused)
    );
    assert_eq!(tv.last_power_state(), AttentionState::Screensaver);
    tv.play_pause().await.unwrap();
    // Play, sent as `play` does without MRP.
    assert_sent(&log, &[(5, 1), (5, 2)], &[1]);
    assert_eq!(tv.last_power_state(), AttentionState::Awake);
    tv.play_pause().await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(5, 1), (5, 2), (14, 1), (14, 2)], &[1]);
}

/// A `play_pause` that is dropped before Menu is answered gives back the
/// wake, so the next call wakes the device again.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn play_pause_dropped_before_menu_answer_keeps_screensaver() {
    let (tv, log) = apple_tv_with(Log {
        attention: Some(2),
        hold_menu: true,
        ..Log::default()
    })
    .await;
    tokio::select! {
        biased;
        () = log.wait(|l| l.hid.contains(&(5, 1))) => {}
        result = tv.play_pause() => panic!("{result:?}"),
    }
    assert_eq!(tv.last_power_state(), AttentionState::Screensaver);
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    // The release comes from the drop guard of the key press.
    assert_sent(&log, &[(5, 1), (5, 2)], &[]);
}

/// In the screensaver while playing, `play_pause` only wakes the device.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn play_pause_in_screensaver_while_playing_only_wakes() {
    let (tv, log) = apple_tv_with(Log {
        attention: Some(2),
        ..Log::default()
    })
    .await;
    assert_eq!(
        tv.now_playing().borrow().state,
        Some(ratv::mrp::PlaybackState::Playing)
    );
    tv.play_pause().await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(5, 1), (5, 2)], &[]);
}

/// A power state that the device sends during the wake is kept.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn play_pause_in_screensaver_keeps_newer_state() {
    let (tv, log) = apple_tv_with(Log {
        attention: Some(2),
        menu_event: Some(1),
        ..Log::default()
    })
    .await;
    tv.play_pause().await.unwrap();
    assert_eq!(tv.last_power_state(), AttentionState::Asleep);
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(5, 1), (5, 2)], &[]);
}

/// When the connect fetch fails, a later `power_state` answer sets the last
/// power state, so `play_pause` wakes the device.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn power_state_answer_stored_when_connect_fetch_failed() {
    let (tv, log) = apple_tv_with(Log {
        attention: Some(2),
        fail_attention: true,
        ..Log::default()
    })
    .await;
    assert_eq!(tv.last_power_state(), AttentionState::Unknown);
    assert_eq!(tv.power_state().await.unwrap(), AttentionState::Screensaver);
    assert_eq!(tv.last_power_state(), AttentionState::Screensaver);
    tv.play_pause().await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(5, 1), (5, 2)], &[]);
}

/// A connect fetch answer that is unknown is not stored, so a later
/// `power_state` answer sets the last power state and `play_pause` wakes
/// the device.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn unknown_fetch_answer_is_not_stored() {
    let (tv, log) = apple_tv_with(Log {
        attention_once: Some(0),
        attention: Some(2),
        ..Log::default()
    })
    .await;
    assert_eq!(tv.last_power_state(), AttentionState::Unknown);
    assert_eq!(tv.power_state().await.unwrap(), AttentionState::Screensaver);
    assert_eq!(tv.last_power_state(), AttentionState::Screensaver);
    tv.play_pause().await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(5, 1), (5, 2)], &[]);
}

/// When Menu fails while the device sends a state, that state is kept.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn play_pause_menu_error_keeps_newer_state() {
    let (tv, log) = apple_tv_with(Log {
        attention: Some(2),
        menu_event: Some(4),
        menu_error: true,
        ..Log::default()
    })
    .await;
    assert!(tv.play_pause().await.is_err());
    assert_eq!(tv.last_power_state(), AttentionState::Idle);
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(5, 1), (5, 2)], &[]);
}

/// When Menu fails, the screensaver state comes back, so the next call
/// tries to wake again.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn play_pause_menu_error_keeps_screensaver() {
    let (tv, log) = apple_tv_with(Log {
        attention: Some(2),
        menu_error: true,
        ..Log::default()
    })
    .await;
    let err = tv.play_pause().await.unwrap_err();
    assert!(
        matches!(err, Error::Companion(ratv_companion::Error::Device { .. })),
        "{err}"
    );
    assert_eq!(tv.last_power_state(), AttentionState::Screensaver);
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(5, 1), (5, 2)], &[]);
}

/// Two `play_pause` calls at the same time in the screensaver: only one
/// presses Menu, the other toggles.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn play_pause_at_same_time_wakes_once() {
    let (tv, log) = apple_tv_with(Log {
        attention: Some(2),
        ..Log::default()
    })
    .await;
    let (a, b) = tokio::join!(biased; tv.play_pause(), tv.play_pause());
    a.unwrap();
    b.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    let (mut hid, media) = {
        let log = log.lock().unwrap();
        (log.hid.clone(), log.media.clone())
    };
    hid.sort_unstable();
    assert_eq!(
        (hid.as_slice(), media.as_slice()),
        (&[(5, 1), (5, 2), (14, 1), (14, 2)][..], &[][..])
    );
}

/// `play_pause` toggles while the device is awake, and wakes it after a
/// screensaver event.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn play_pause_after_screensaver_event() {
    let (tv, log) = apple_tv_with(Log::default()).await;
    assert_eq!(tv.last_power_state(), AttentionState::Awake);
    tv.play_pause().await.unwrap();
    assert_sent(&log, &[(14, 1), (14, 2)], &[]);
    let client = tv.companion().unwrap();
    client.request(&SendSystemStatus(2)).await.unwrap();
    assert_eq!(tv.last_power_state(), AttentionState::Screensaver);
    tv.play_pause().await.unwrap();
    tv.close().await.unwrap();
    log.assert_closes(1).await;
    assert_sent(&log, &[(14, 1), (14, 2), (5, 1), (5, 2)], &[]);
    assert_eq!(tv.last_power_state(), AttentionState::Unknown);
}

/// A closed Companion connects again, and the new handle has the merged
/// now playing again.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_connects_missing_companion() {
    use ratv::{AppleTv, Endpoints, Protocol};

    let (creds, controller) = pair().await;
    let log = Fake::default();
    let endpoints = Endpoints::new(Some(listen(controller, log.clone()).await), None);
    let tv = AppleTv::connect(&endpoints, &creds, &options())
        .await
        .unwrap();
    assert!(tv.is_open(Protocol::Companion));
    assert!(!tv.is_open(Protocol::Mrp));
    assert!(tv.connect_error(Protocol::Mrp).is_none());

    tv.companion().unwrap().close().await.unwrap();
    assert!(!tv.is_open(Protocol::Companion));
    let new = tv
        .connect_missing(&endpoints, &creds, &options())
        .await
        .unwrap()
        .unwrap();
    assert!(new.is_open(Protocol::Companion));
    assert!(!tv.is_open(Protocol::Companion));
    let np = new.now_playing().borrow().clone();
    assert_eq!(np.title.as_deref(), Some("Nocturne"));
    new.turn_on().await.unwrap();
    new.close().await.unwrap();
    // The first connection and the new one.
    log.assert_closes(2).await;
}

/// Options that are refused, each with the argument it names: every time
/// limit of zero and an empty AirPlay password.
fn invalid_client_options() -> [(ClientOptions, Argument); 5] {
    let with = |change: fn(&mut ClientOptions)| {
        let mut options = options();
        change(&mut options);
        options
    };
    [
        (with(|o| o.timeout = Duration::ZERO), Argument::Timeout),
        (
            with(|o| o.connect_timeout = Some(Duration::ZERO)),
            Argument::ConnectTimeout,
        ),
        (
            with(|o| o.stall_timeout = Some(Duration::ZERO)),
            Argument::StallTimeout,
        ),
        (
            with(|o| o.write_timeout = Duration::ZERO),
            Argument::WriteTimeout,
        ),
        (
            with(|o| o.airplay_password = Some(ratv::SecretString::from(""))),
            Argument::Password,
        ),
    ]
}

/// Fails if the result is not `InvalidArgument` with `argument`.
fn assert_invalid<T: std::fmt::Debug>(result: Result<T, Error>, argument: Argument) {
    match result {
        Err(Error::InvalidArgument(a)) if a == argument => {}
        other => panic!("{other:?}"),
    }
}

/// Fails if the client wrote to `device_io`.
async fn assert_nothing_sent(mut device_io: DuplexStream) {
    let mut sent = Vec::new();
    tokio::time::timeout(WAIT_LIMIT, device_io.read_to_end(&mut sent))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sent, []);
}

/// Connect and pairing with a time limit of zero fail before they connect.
/// So does a connect with an empty AirPlay password.
#[tokio::test]
async fn zero_time_limits_are_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let creds = Credentials::new(
        [1; 32],
        [2; 32].into(),
        DEVICE_ID.to_vec(),
        b"client".to_vec(),
    );
    for (options, argument) in invalid_client_options() {
        assert_invalid(
            companion::Client::connect(addr, &creds, &options).await,
            argument,
        );
        let (client_io, device_io) = tokio::io::duplex(64);
        assert_invalid(
            companion::Client::connect_stream(client_io, &creds, &options).await,
            argument,
        );
        assert_nothing_sent(device_io).await;
    }

    let mut pair_options = PairOptions::default();
    pair_options.timeout = Duration::ZERO;
    assert_invalid(
        companion::pair(addr, &pair_options).await,
        Argument::Timeout,
    );
    let (client_io, device_io) = tokio::io::duplex(64);
    assert_invalid(
        companion::pair_stream(client_io, &pair_options).await,
        Argument::Timeout,
    );
    assert_nothing_sent(device_io).await;

    // A name with a line break is refused in the same way.
    let mut pair_options = PairOptions::default();
    pair_options.name = "TV\r\nX-Other: 1".into();
    assert_invalid(companion::pair(addr, &pair_options).await, Argument::Name);
    let (client_io, device_io) = tokio::io::duplex(64);
    assert_invalid(
        companion::pair_stream(client_io, &pair_options).await,
        Argument::Name,
    );
    assert_nothing_sent(device_io).await;

    // Own limit: a connect that must not come. A connect by the
    // calls above is done before they return, so this finds it.
    let accepted = tokio::time::timeout(Duration::from_millis(50), listener.accept()).await;
    assert!(accepted.is_err(), "connected");
}

/// `device_id` is sent as `_i` and `_pubID`. Without it, the id made from
/// the credentials is sent, the same on each connect.
#[tokio::test]
async fn device_id_is_sent() {
    let (creds, controller) = pair().await;
    let connect = async |options: &ClientOptions| {
        let log = Fake::default();
        let (client_io, device_io) = tokio::io::duplex(8192);
        spawn_fake(
            &log,
            device_session(device_io, controller.clone(), log.clone()),
        );
        let client = companion::Client::connect_stream(client_io, &creds, options)
            .await
            .unwrap();
        client.close().await.unwrap();
        log.assert_closes(1).await;
        log.lock().unwrap().system_ids.clone().unwrap()
    };
    let mut options = options();
    options.device_id = Some("0a-1b-2c-3d-4e-5f".parse().unwrap());
    let given = "0A:1B:2C:3D:4E:5F".to_owned();
    assert_eq!(connect(&options).await, (given.clone(), given.clone()));

    options.device_id = None;
    let (id, pub_id) = connect(&options).await;
    assert_eq!(id, pub_id);
    assert_ne!(id, given);
    let mac: ratv::MacAddress = id.parse().unwrap();
    assert_eq!(mac.to_string(), id);
    // Locally administered, unicast.
    assert_eq!(mac.0[0] & 0x03, 0x02);
    assert_eq!(connect(&options).await, (id.clone(), id));
}

/// `close` stops the session and closes the connection gracefully.
#[tokio::test]
async fn close_is_graceful() {
    let (client, log) = connect().await;
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert!(log.lock().unwrap().session_stopped);
}

/// Dropping the last clone stops the session and closes the connection
/// gracefully, as `close` does. A message that was queued before is sent
/// first.
#[tokio::test]
async fn drop_of_last_clone_is_graceful() {
    let (client, log) = connect().await;
    let clone = client.clone();
    drop(client);
    clone.press(HidCommand::Up).await.unwrap();
    // Only queued: the device does not answer the screensaver key.
    clone.press(HidCommand::Screensaver).await.unwrap();
    drop(clone);
    log.assert_closes(1).await;
    // The same close messages as for `close`, in the same order.
    assert_eq!(close_labels(&log), CLOSE);
    let log = log.lock().unwrap();
    assert_eq!(log.hid, [(1, 1), (1, 2), (11, 1), (11, 2)]);
}

/// A `Siri` holds a clone: the connection stays open until it is finished.
/// Then the drop of its clone closes gracefully.
#[tokio::test]
async fn drop_after_siri_is_graceful() {
    let (client, log) = connect().await;
    let options = companion::SiriOptions::default();
    let mut siri = client.start_siri(&options).await.unwrap();
    drop(client);
    siri.send(&[0; 4]).await.unwrap();
    siri.finish().await.unwrap();
    log.assert_closes(1).await;
    let log = log.lock().unwrap();
    assert!(log.session_stopped);
    assert_eq!(log.siri, ["click", "down", "start", "4", "up", "stop"]);
}

/// A `Fake` panics when it is dropped after a client session started on it,
/// and the test did not check the closes.
#[tokio::test]
#[should_panic(expected = "did not check the closes")]
async fn a_fake_without_close_check_panics() {
    let (client, log) = connect().await;
    drop(client);
    drop(log);
}

/// The fake sees a stream that is dropped as a plain close, and a `Fake`
/// with a plain close panics when it is dropped, unless the test allows it.
#[tokio::test]
async fn a_dropped_stream_is_a_plain_close_for_the_fake() {
    let (mut device, client) = tokio::io::duplex(64);
    drop(client);
    assert!(!client_waits_for_close(&mut device).await);
    let log = Fake::default();
    log.lock().unwrap().closes.add(false);
    let dropped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(log)));
    assert!(dropped.is_err(), "the fake did not see the plain close");
    let log = Fake::default();
    log.lock().unwrap().closes.add(false);
    log.allow_plain_close();
    drop(log);
}

/// Payload of a text field with `before` and `after` as the text on each
/// side of the cursor, and every other part of [`DevicePayload::of`].
fn field_payload(before: &str, after: &str) -> DevicePayload {
    DevicePayload::of(&DeviceText {
        before: before.into(),
        after: after.into(),
        ..DeviceText::default()
    })
}

/// Connects to a fake device that answers the `_tiStart` of the connect
/// with `payload`.
async fn connect_with_field(payload: DevicePayload) -> (companion::Client, Fake) {
    connect_with(Log {
        text_start_answers: vec![(1, TextStart::Payload(payload))],
        ..Log::default()
    })
    .await
}

/// Connects to a fake device whose focused text field has `before` and
/// `after` as the text on each side of the cursor.
async fn connect_field(before: &str, after: &str) -> (companion::Client, Fake) {
    connect_with(Log {
        text_field: DeviceText {
            before: before.into(),
            after: after.into(),
            ..DeviceText::default()
        },
        ..Log::default()
    })
    .await
}

/// A fake device that answers the `_tiStart` of the connect with an error,
/// so the text session is not started after the connect. `answers` are the
/// answers to the later `_tiStart` requests, by request number from 2 on.
fn failed_start(mut answers: Vec<(usize, TextStart)>) -> Log {
    answers.push((1, TextStart::Error));
    Log {
        text_start_answers: answers,
        ..Log::default()
    }
}

/// A `_tiStart` answer that the device holds until after the limit of the
/// client.
fn late_text_start() -> TextStart {
    TextStart::Held {
        payload: field_payload("late", ""),
        late: true,
    }
}

/// Labels of the text messages and `_interest` events that the device read
/// after the start messages.
fn text_labels(log: &Watched<Log>) -> Vec<String> {
    let labels = labels(log);
    let after = labels.iter().skip(START.len());
    after
        .filter(|l| l.starts_with("_ti") || l.starts_with("_interest"))
        .cloned()
        .collect()
}

/// Number of messages with `label` that the device read.
fn count(log: &Watched<Log>, label: &str) -> usize {
    labels(log).iter().filter(|l| *l == label).count()
}

/// Whether `{:?}` of `client` shows a kept text field.
fn field_kept(client: &companion::Client) -> bool {
    let text = format!("{client:?}");
    let kept = text.contains("TextState { field: true, .. }");
    assert!(
        kept || text.contains("TextState { field: false, .. }"),
        "{text}"
    );
    kept
}

/// A text event of the device.
const fn device_event(id: &'static str, payload: DevicePayload) -> TextEvent {
    TextEvent { id, payload }
}

/// Makes the device send `events`, and waits until it sent them.
async fn device_sends(log: &Watched<Log>, events: Vec<TextEvent>) {
    let sent = log.lock().unwrap().sent_text_events.len() + events.len();
    log.lock().unwrap().text_events = events;
    log.wait(|l| l.text_events.is_empty() && l.sent_text_events.len() == sent)
        .await;
}

/// The next event of `events`, which must be a text event.
async fn next_text_event(events: &mut tokio::sync::broadcast::Receiver<Event>) -> Event {
    loop {
        let event = tokio::time::timeout(WAIT_LIMIT, events.recv())
            .await
            .unwrap()
            .unwrap();
        if is_text_event(event) {
            return event;
        }
    }
}

/// True for the three text events.
const fn is_text_event(event: Event) -> bool {
    matches!(
        event,
        Event::TextInputStarted | Event::TextInputStopped | Event::TextInputChanged
    )
}

/// The text events that wait in `events`, in their order.
fn text_events(events: &mut tokio::sync::broadcast::Receiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter(|event| is_text_event(*event))
        .collect()
}

/// What the library keeps of the focused text field, as the two reads give
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum KeptText {
    /// No text field has focus.
    None,
    /// The field: the text before and after the cursor, the title and the
    /// secure flag.
    Field(String, String, Option<String>, Option<bool>),
    /// The reads fail with `InvalidField` for this name.
    Unreadable(&'static str),
}

/// A [`KeptText::Field`].
fn kept(before: &str, after: &str, title: Option<&str>, secure: Option<bool>) -> KeptText {
    KeptText::Field(
        before.into(),
        after.into(),
        title.map(str::to_owned),
        secure,
    )
}

/// Reads the kept text field with `text_field`, and checks that `text`
/// gives the same.
async fn kept_text(client: &companion::Client) -> KeptText {
    let text = client.text().await;
    match client.text_field().await {
        Ok(None) => {
            assert_eq!(text.unwrap(), None);
            KeptText::None
        }
        Ok(Some(field)) => {
            let whole = format!("{}{}", field.text_before, field.text_after);
            assert_eq!(text.unwrap(), Some(whole));
            KeptText::Field(
                field.text_before,
                field.text_after,
                field.title,
                field.secure,
            )
        }
        Err(Error::Companion(ratv_companion::Error::InvalidField(name))) => {
            let err = text.unwrap_err();
            assert!(
                matches!(
                    err,
                    Error::Companion(ratv_companion::Error::InvalidField(n)) if n == name
                ),
                "{err}"
            );
            KeptText::Unreadable(name)
        }
        Err(err) => panic!("unexpected {err}"),
    }
}

/// Payloads of a `_tiStart` answer or a `_tiStarted` event, each with a
/// name and the field that the library keeps after it.
fn start_payloads() -> Vec<(&'static str, DevicePayload, KeptText)> {
    let full = field_payload("ab", "cd");
    let search = kept("ab", "cd", Some("Search"), Some(false));
    let document = |before, after| Some(DeviceDocument { before, after });
    vec![
        ("field", full.clone(), search.clone()),
        ("no _tiD", DevicePayload::EMPTY, KeptText::None),
        (
            "prompt and title",
            DevicePayload {
                traits: Some(DeviceTraits {
                    prompt: Some("Prompt".into()),
                    title: Some("Title".into()),
                    secure: Some(true),
                }),
                ..full.clone()
            },
            kept("ab", "cd", Some("Prompt"), Some(true)),
        ),
        // The title of the field before does not stay.
        (
            "only a session UUID",
            DevicePayload {
                document: None,
                traits: None,
                ..full.clone()
            },
            kept("", "", None, None),
        ),
        (
            "$null texts",
            DevicePayload {
                document: document(Text::Null, Text::Null),
                ..full.clone()
            },
            kept("", "", Some("Search"), Some(false)),
        ),
        (
            "no text after the cursor",
            DevicePayload {
                document: document(Text::Set("ab".into()), Text::Missing),
                ..full.clone()
            },
            kept("ab", "", Some("Search"), Some(false)),
        ),
        (
            "no _tiV",
            DevicePayload {
                version: None,
                ..full.clone()
            },
            search.clone(),
        ),
        (
            "_tiV 2",
            DevicePayload {
                version: Some(2),
                ..full.clone()
            },
            KeptText::None,
        ),
        (
            "_tiV 2, no plist",
            DevicePayload {
                version: Some(2),
                data: PayloadData::NotPlist,
                ..full.clone()
            },
            KeptText::None,
        ),
        (
            "no plist",
            DevicePayload {
                data: PayloadData::NotPlist,
                ..full.clone()
            },
            KeptText::Unreadable("_tiD"),
        ),
        (
            "no session UUID",
            DevicePayload {
                uuid: None,
                ..full.clone()
            },
            KeptText::Unreadable("sessionUUID"),
        ),
        (
            "session UUID of 15 bytes",
            DevicePayload {
                uuid: Some(vec![7; 15]),
                ..full.clone()
            },
            KeptText::Unreadable("sessionUUID"),
        ),
        // Readable again after payloads that were not.
        ("field after one that was not read", full, search),
    ]
}

/// The `_tiStart` answer of the connect sets the kept text field from its
/// payload alone, and gives no event. The reads send no message.
#[tokio::test]
async fn ti_start_answer_sets_the_kept_field() {
    for (name, payload, expected) in start_payloads() {
        let (client, log) = connect_with_field(payload).await;
        let mut events = client.events();
        assert_eq!(kept_text(&client).await, expected, "{name}");
        assert_eq!(field_kept(&client), matches!(expected, KeptText::Field(..)));
        settle(&client).await;
        assert_eq!(text_events(&mut events), Vec::<Event>::new(), "{name}");
        assert_eq!(text_labels(&log), [""; 0], "{name}");
        client.close().await.unwrap();
        assert_eq!(close_labels(&log), CLOSE, "{name}");
        log.assert_closes(1).await;
    }
}

/// A `_tiStarted` event sets the kept text field from its payload alone: no
/// part of the field before stays. A read right after the event sees the
/// new state.
#[tokio::test]
async fn ti_started_event_sets_the_kept_field() {
    let (client, log) = connect().await;
    let mut events = client.events();
    for (name, payload, expected) in start_payloads() {
        device_sends(&log, vec![device_event("_tiStarted", payload)]).await;
        let event = next_text_event(&mut events).await;
        assert_eq!(event, Event::TextInputStarted, "{name}");
        assert_eq!(kept_text(&client).await, expected, "{name}");
    }
    settle(&client).await;
    assert_eq!(text_events(&mut events), Vec::<Event>::new());
    assert_eq!(text_labels(&log), [""; 0]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// After a `_tiStopped` event no text field is kept: the reads give `None`,
/// and a write fails with `NoTextField` and sends nothing, also no
/// `_tiStart`.
#[tokio::test]
async fn ti_stopped_event_drops_the_kept_field() {
    let (client, log) = connect().await;
    let mut events = client.events();
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    device_sends(&log, vec![device_event("_tiStopped", DevicePayload::EMPTY)]).await;
    assert_eq!(next_text_event(&mut events).await, Event::TextInputStopped);
    assert_eq!(kept_text(&client).await, KeptText::None);
    let err = client.set_text("a").await.unwrap_err();
    assert!(matches!(err, Error::NoTextField), "{err}");
    assert!(err.is_not_sent());
    settle(&client).await;
    assert_eq!(text_labels(&log), [""; 0]);
    // The text session stays started.
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// A `_tiC` event of the device replaces the parts of the kept field that
/// its payload has. A read right after the event sees the new state.
#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one session that sends each kind of payload"
)]
async fn ti_c_event_changes_the_kept_field() {
    let (client, log) = connect_with_field(field_payload("ab", "cd")).await;
    let mut events = client.events();
    let search = kept("ab", "cd", Some("Search"), Some(false));
    let full = field_payload("other", "text");
    let document = |before: &str, after| {
        Some(DeviceDocument {
            before: Text::Set(before.into()),
            after,
        })
    };
    // Sends one `_tiC` event with `payload`, which gives one event.
    let changed = async |events: &mut tokio::sync::broadcast::Receiver<Event>, payload| {
        device_sends(&log, vec![device_event("_tiC", payload)]).await;
        assert_eq!(next_text_event(events).await, Event::TextInputChanged);
    };

    // No `_tiD`: no change and no event, also with `_tiV` 2.
    let no_data = DevicePayload {
        version: Some(2),
        ..DevicePayload::EMPTY
    };
    let events_sent = vec![
        device_event("_tiC", DevicePayload::EMPTY),
        device_event("_tiC", no_data),
    ];
    device_sends(&log, events_sent).await;
    settle(&client).await;
    assert_eq!(text_events(&mut events), Vec::<Event>::new());
    assert_eq!(kept_text(&client).await, search);

    // `_tiV` 2 with a `_tiD`: no change, one event. The `_tiD` is not read.
    for data in [PayloadData::Archive, PayloadData::NotPlist] {
        let payload = DevicePayload {
            version: Some(2),
            data,
            ..full.clone()
        };
        changed(&mut events, payload).await;
        assert_eq!(kept_text(&client).await, search, "{data:?}");
    }

    // The same text: one event.
    changed(&mut events, field_payload("ab", "cd")).await;
    assert_eq!(kept_text(&client).await, search);

    // Only the document state: the title and the secure flag stay.
    let payload = DevicePayload {
        uuid: None,
        document: document("xy", Text::Set("z".into())),
        traits: None,
        ..full.clone()
    };
    changed(&mut events, payload).await;
    let expected = kept("xy", "z", Some("Search"), Some(false));
    assert_eq!(kept_text(&client).await, expected);
    // A change after it has the kept session UUID: the device checks it.
    client.append_text("!").await.unwrap();
    settle(&client).await;
    let expected = kept("xy!", "z", Some("Search"), Some(false));
    assert_eq!(kept_text(&client).await, expected);

    // A payload of the device replaces the own change. A document state
    // without the text after the cursor gives an empty one.
    let payload = DevicePayload {
        uuid: None,
        document: document("q", Text::Missing),
        traits: None,
        ..full.clone()
    };
    changed(&mut events, payload).await;
    let expected = kept("q", "", Some("Search"), Some(false));
    assert_eq!(kept_text(&client).await, expected);

    // Only the traits: the texts stay.
    let payload = DevicePayload {
        uuid: None,
        document: None,
        traits: Some(DeviceTraits {
            prompt: None,
            title: Some("Name".into()),
            secure: Some(true),
        }),
        ..full.clone()
    };
    changed(&mut events, payload).await;
    let named = kept("q", "", Some("Name"), Some(true));
    assert_eq!(kept_text(&client).await, named);

    // Another session UUID: the next change has it, which the device checks.
    let payload = DevicePayload {
        uuid: Some(vec![9; 16]),
        document: None,
        traits: None,
        ..full.clone()
    };
    changed(&mut events, payload).await;
    assert_eq!(kept_text(&client).await, named);
    client.append_text("r").await.unwrap();
    settle(&client).await;
    assert_eq!(log.lock().unwrap().text_operations.len(), 2);
    let named = kept("qr", "", Some("Name"), Some(true));
    assert_eq!(kept_text(&client).await, named);

    // Not a plist: not readable. Every text call fails and sends nothing.
    let payload = DevicePayload {
        data: PayloadData::NotPlist,
        ..full.clone()
    };
    changed(&mut events, payload).await;
    assert_eq!(kept_text(&client).await, KeptText::Unreadable("_tiD"));
    // Without a kept field, a payload without a session UUID changes nothing.
    let no_uuid = DevicePayload {
        uuid: None,
        ..full.clone()
    };
    changed(&mut events, no_uuid.clone()).await;
    assert_eq!(kept_text(&client).await, KeptText::Unreadable("_tiD"));
    // One with a session UUID gives a field, from the payload alone.
    let payload = DevicePayload {
        traits: None,
        ..full.clone()
    };
    changed(&mut events, payload).await;
    assert_eq!(kept_text(&client).await, kept("other", "text", None, None));

    // The same from "no field".
    device_sends(&log, vec![device_event("_tiStopped", DevicePayload::EMPTY)]).await;
    assert_eq!(next_text_event(&mut events).await, Event::TextInputStopped);
    changed(&mut events, no_uuid).await;
    assert_eq!(kept_text(&client).await, KeptText::None);
    changed(&mut events, full).await;
    let expected = kept("other", "text", Some("Search"), Some(false));
    assert_eq!(kept_text(&client).await, expected);

    settle(&client).await;
    assert_eq!(text_events(&mut events), Vec::<Event>::new());
    assert_eq!(text_labels(&log), ["_tiC", "_tiC"]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// In the state "not readable", each text call fails with the error of the
/// payload and sends nothing.
#[tokio::test]
async fn text_calls_fail_while_the_field_is_not_readable() {
    let payload = DevicePayload {
        data: PayloadData::NotPlist,
        ..field_payload("ab", "cd")
    };
    let (client, log) = connect_with_field(payload).await;
    assert_eq!(kept_text(&client).await, KeptText::Unreadable("_tiD"));
    for result in [
        client.set_text("a").await,
        client.append_text("a").await,
        client.append_text("").await,
        client.clear_text().await,
        client.delete_text(1).await,
        client.delete_text(0).await,
    ] {
        let err = result.unwrap_err();
        assert!(
            matches!(
                err,
                Error::Companion(ratv_companion::Error::InvalidField("_tiD"))
            ),
            "{err}"
        );
    }
    settle(&client).await;
    assert_eq!(text_labels(&log), [""; 0]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// The connect registers the three text events right before `_tiStart`,
/// one `_interest` event for each, also when the device answers `_tiStart`
/// with an error. `close` removes them in the same order.
#[tokio::test]
async fn text_registrations_come_before_ti_start() {
    let (client, log) = connect_with(failed_start(vec![])).await;
    assert_eq!(labels(&log), START);
    client.close().await.unwrap();
    {
        let l = log.lock().unwrap();
        let interests = l.seen.messages.iter().filter(|m| m.id == "_interest");
        let text: Vec<_> = interests
            .filter(|m| {
                let mut names = m.register.iter().chain(&m.deregister).flatten();
                names.any(|n| TEXT_EVENTS.contains(&n.as_str()))
            })
            .map(|m| (m.register.clone(), m.deregister.clone()))
            .collect();
        let one = |name: &str| Some(vec![name.to_owned()]);
        let mut expected: Vec<_> = TEXT_EVENTS.iter().map(|n| (one(n), None)).collect();
        expected.extend(TEXT_EVENTS.iter().map(|n| (None, one(n))));
        assert_eq!(text, expected);
    }
    assert_eq!(close_labels(&log), close_without(&["_tiStop"]));
    log.assert_closes(1).await;
}

/// On a started text session, the text calls send no `_tiStart`, no
/// `_tiStop` and no `_interest`, and the reads send no message.
#[tokio::test]
async fn text_calls_use_the_text_session_of_the_connect() {
    let (client, log) = connect().await;
    settle(&client).await;
    let before = labels(&log).len();
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    assert!(client.text_field().await.unwrap().is_some());
    // Only the request of `settle`.
    settle(&client).await;
    assert_eq!(labels(&log).len(), before + 1);

    client.append_text("lo").await.unwrap();
    client.delete_text(1).await.unwrap();
    client.set_text("abc").await.unwrap();
    client.clear_text().await.unwrap();
    assert_eq!(client.text().await.unwrap().as_deref(), Some(""));
    settle(&client).await;
    assert_eq!(text_labels(&log), ["_tiC"; 4]);
    client.close().await.unwrap();
    assert_eq!(count(&log, "_tiStart"), 1);
    assert_eq!(count(&log, "_tiStop"), 1);
    log.assert_closes(1).await;
}

/// Connects to a fake device with `log`, with a step limit of 5 s on a
/// paused clock.
async fn connect_paused(log: Log) -> (companion::Client, Fake) {
    let (creds, controller) = pair().await;
    let log = Fake::new(log);
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let opts = step_options();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let client = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .unwrap();
    (client, log)
}

/// When the `_tiStart` of the connect got no answer in time, the first text
/// call sends one, and the next call sends none.
#[tokio::test]
async fn first_text_call_starts_a_text_session_that_is_not_started() {
    let log = Log {
        text_start_answers: vec![(1, TextStart::Silent)],
        ..Log::default()
    };
    let (client, log) = connect_paused(log).await;
    assert_eq!(count(&log, "_tiStart"), 1);
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    assert_eq!(count(&log, "_tiStart"), 2);
    client.append_text("p").await.unwrap();
    assert_eq!(client.text().await.unwrap().as_deref(), Some("help"));
    settle(&client).await;
    assert_eq!(text_labels(&log), ["_tiStart", "_tiC"]);
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// A `_tiStart` of the connect without an answer at the step limit is not
/// kept: its late answer is dropped, and the first text call sends
/// `_tiStart`.
#[tokio::test]
async fn late_answer_to_the_ti_start_of_the_connect_is_dropped() {
    let log = Log {
        text_start_answers: vec![(1, late_text_start())],
        ..Log::default()
    };
    let (client, log) = connect_paused(log).await;
    log.lock().unwrap().release(Held::Text);
    log.wait(|l| l.held.is_empty() && l.released.is_empty())
        .await;
    // Its answer comes after the late one.
    settle(&client).await;
    assert!(!field_kept(&client));
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    assert_eq!(count(&log, "_tiStart"), 2);
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// An answer that comes after the limit of its `_tiStart` is dropped, and
/// the next call sends `_tiStart` again: with a call that waited until the
/// limit, and with a call whose future was dropped before the limit.
#[tokio::test]
async fn late_answer_to_the_ti_start_of_a_text_call_is_dropped() {
    for waited in [true, false] {
        let log = failed_start(vec![(2, late_text_start())]);
        let (client, log) = connect_with(log).await;
        pause_clock();
        if waited {
            let err = client.text().await.unwrap_err();
            assert!(matches!(err, Error::NoAnswer("_tiStart")), "{err}");
            assert!(!err.is_not_sent());
        } else {
            // Own limit: the call must still wait when it is dropped.
            let call = tokio::time::timeout(Duration::from_secs(1), client.text()).await;
            assert!(call.is_err(), "{call:?}");
            // Past the limit of the `_tiStart`.
            tokio::time::sleep(WAIT_LIMIT).await;
        }
        log.lock().unwrap().release(Held::Text);
        log.wait(|l| l.held.is_empty() && l.released.is_empty())
            .await;
        // Its answer comes after the late one.
        settle(&client).await;
        assert!(!field_kept(&client), "{waited}");
        assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
        assert_eq!(count(&log, "_tiStart"), 3, "{waited}");
        client.close().await.unwrap();
        assert_eq!(close_labels(&log), CLOSE, "{waited}");
        log.assert_closes(1).await;
        tokio::time::resume();
    }
}

/// A `_tiStarted` event sets the kept field also while the text session is
/// not started. The next call still sends `_tiStart`, and its answer
/// replaces the field.
#[tokio::test]
async fn ti_started_event_is_read_before_the_text_session_starts() {
    let (client, log) = connect_with(Log {
        no_text_field: true,
        ..failed_start(vec![])
    })
    .await;
    let mut events = client.events();
    assert!(!field_kept(&client));
    let started = device_event("_tiStarted", field_payload("ab", "cd"));
    device_sends(&log, vec![started]).await;
    assert_eq!(next_text_event(&mut events).await, Event::TextInputStarted);
    assert!(field_kept(&client));
    assert_eq!(count(&log, "_tiStart"), 1);
    // The answer has no text field.
    assert_eq!(client.text().await.unwrap(), None);
    assert_eq!(count(&log, "_tiStart"), 2);
    assert!(!field_kept(&client));
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// A call that is polled only after a newer `_tiStart` finished starts
/// again: on a started text session it returns the field, and after a
/// close it fails with `Closed`.
#[tokio::test]
async fn text_call_polled_after_a_newer_ti_start_starts_again() {
    for close in [false, true] {
        let mut answers = vec![(2, TextStart::Error)];
        if close {
            answers.push((3, TextStart::Error));
        }
        let (client, log) = connect_with(failed_start(answers)).await;
        let mut first = std::pin::pin!(client.text());
        // Queues the second `_tiStart`.
        assert!(poll_once(first.as_mut()).is_none());
        log.wait(|l| l.text_starts == 2).await;
        // Its answer comes after the error answer.
        settle(&client).await;
        // The third `_tiStart` finishes before the first call runs again.
        let second = client.text().await;
        assert_eq!(count(&log, "_tiStart"), 3);
        let first = if close {
            let err = second.unwrap_err();
            assert!(matches!(err, Error::Companion(_)), "{err}");
            client.close().await.unwrap();
            let err = tokio::time::timeout(WAIT_LIMIT, first)
                .await
                .unwrap()
                .unwrap_err();
            assert!(matches!(err, Error::Closed), "{err}");
            assert!(err.is_not_sent());
            None
        } else {
            assert_eq!(second.unwrap().as_deref(), Some("hel"));
            let first = tokio::time::timeout(WAIT_LIMIT, first).await.unwrap();
            client.close().await.unwrap();
            first.unwrap()
        };
        assert_eq!(first.is_some(), !close);
        assert_eq!(count(&log, "_tiStart"), 3, "{close}");
        log.assert_closes(1).await;
    }
}

/// Two calls at the same time while no `_tiStart` waits send one
/// `_tiStart`, and both get its result: the field, the error answer, or
/// `NoAnswer`. A failed `_tiStart` without an answer is no silent timeout.
#[tokio::test]
async fn text_calls_at_the_same_time_share_one_ti_start() {
    // Both get the field.
    let (client, log) = connect_with(failed_start(vec![])).await;
    let (text, field) = tokio::join!(client.text(), client.text_field());
    assert_eq!(text.unwrap().as_deref(), Some("hel"));
    assert_eq!(field.unwrap().unwrap().text_before, "hel");
    assert_eq!(count(&log, "_tiStart"), 2);
    client.close().await.unwrap();
    log.assert_closes(1).await;

    // Both fail with the error answer, and no `_tiC` is sent. The next call
    // sends `_tiStart` again.
    let (client, log) = connect_with(failed_start(vec![(2, TextStart::Error)])).await;
    let (append, set) = tokio::join!(client.append_text("x"), client.set_text("y"));
    for err in [append.unwrap_err(), set.unwrap_err()] {
        assert!(
            matches!(
                err,
                Error::Companion(ratv_companion::Error::Device { code: 58_822, .. })
            ),
            "{err}"
        );
    }
    assert_eq!(count(&log, "_tiStart"), 2);
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    settle(&client).await;
    assert_eq!(text_labels(&log), ["_tiStart", "_tiStart"]);
    client.close().await.unwrap();
    log.assert_closes(1).await;

    // Both fail with `NoAnswer`, and the connection stays open.
    let mut opts = options();
    opts.max_silent_timeouts = 1;
    let log = failed_start(vec![(2, TextStart::Silent)]);
    let (client, log) = connect_with_options(log, &opts).await;
    pause_clock();
    let (text, field) = tokio::join!(client.text(), client.text_field());
    let err = text.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_tiStart")), "{err}");
    let err = field.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("_tiStart")), "{err}");
    assert_eq!(count(&log, "_tiStart"), 2);
    assert!(client.is_connected());
    client.press(HidCommand::Select).await.unwrap();
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), close_without(&["_tiStop"]));
    log.assert_closes(1).await;
}

/// A call that waited for a `_tiStart` that failed gets the error of that
/// `_tiStart`, also when it runs again only after another call queued a new
/// one.
#[tokio::test]
async fn text_call_gets_the_result_of_its_own_ti_start() {
    let held = TextStart::Held {
        payload: field_payload("three", ""),
        late: false,
    };
    let log = failed_start(vec![(2, TextStart::Error), (3, held)]);
    let (client, log) = connect_with(log).await;
    let mut first = std::pin::pin!(client.text());
    assert!(poll_once(first.as_mut()).is_none());
    log.wait(|l| l.text_starts == 2).await;
    // Its answer comes after the error answer.
    settle(&client).await;
    let mut second = std::pin::pin!(client.text());
    assert!(poll_once(second.as_mut()).is_none());
    log.wait(|l| l.held.iter().any(|(_, h, _)| *h == Held::Text))
        .await;
    let err = tokio::time::timeout(WAIT_LIMIT, first)
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::Companion(_)), "{err}");
    log.lock().unwrap().release(Held::Text);
    let second = tokio::time::timeout(WAIT_LIMIT, second).await.unwrap();
    assert_eq!(second.unwrap().as_deref(), Some("three"));
    assert_eq!(count(&log, "_tiStart"), 3);
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// While the device does not read, a `text` call whose future is dropped
/// leaves its `_tiStart` in the outbox. A second call after the limit
/// removes it, queues its own and fails with `SendTimeout`. The device gets
/// no `_tiStart` from either call.
#[tokio::test]
async fn second_text_call_removes_a_ti_start_that_was_not_sent() {
    let log = Fake::new(failed_start(vec![]));
    let mut opts = options();
    opts.max_silent_timeouts = 0;
    let (client, log, blocked) = connect_gated_options(log, opts).await;
    pause_clock();
    block_writes(&client, &blocked).await;
    {
        let mut call = std::pin::pin!(client.text());
        assert!(poll_once(call.as_mut()).is_none());
    }
    // Past the limit of 100 ms.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let err = client.text().await.unwrap_err();
    assert!(matches!(err, Error::SendTimeout("_tiStart")), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle(&client).await;
    assert_eq!(text_labels(&log), [""; 0]);
    client.close().await.unwrap();
    assert_eq!(count(&log, "_tiStart"), 1);
    log.assert_closes(1).await;
}

/// A `_tiStart` that does not fit in the outbox fails only that call. The
/// next call sends `_tiStart`.
#[tokio::test]
async fn text_call_with_full_outbox_fails_alone() {
    let log = Fake::new(failed_start(vec![]));
    let mut opts = options();
    opts.max_silent_timeouts = 0;
    let (client, log, blocked) = connect_gated_options(log, opts).await;
    pause_clock();
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = client.text().await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle_full(&client).await;
    assert_eq!(count(&log, "_tiStart"), 1);
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    assert_eq!(count(&log, "_tiStart"), 2);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A call that waits for a `_tiStart` that is still in the outbox fails
/// with `Disconnected` when the connection closes.
#[tokio::test]
async fn text_call_fails_when_the_connection_closes_before_ti_start_is_sent() {
    let log = Fake::new(failed_start(vec![]));
    let mut opts = options();
    opts.max_silent_timeouts = 0;
    let (client, log, blocked) = connect_gated_options(log, opts).await;
    block_writes(&client, &blocked).await;
    // `biased` polls the call first, which queues the `_tiStart`.
    let fail = async {
        fail_writes(&blocked);
    };
    let both = async { tokio::join!(biased; client.text(), fail) };
    let (result, ()) = tokio::time::timeout(WAIT_LIMIT, both).await.unwrap();
    let err = result.unwrap_err();
    assert!(matches!(err, Error::Disconnected), "{err}");
    assert!(!err.is_not_sent());
    assert!(!client.is_connected());
    // Only writes fail, so the task still closes gracefully.
    log.assert_closes(1).await;
    assert_eq!(count(&log, "_tiStart"), 1);
}

/// Each text call on a closed connection fails with `Closed`, before
/// anything else.
#[tokio::test]
async fn text_calls_on_a_closed_connection_fail() {
    for log in [Log::default(), failed_start(vec![])] {
        let (client, log) = connect_with(log).await;
        client.close().await.unwrap();
        let reads = [
            client.text().await.map(drop),
            client.text_field().await.map(drop),
        ];
        let writes = [
            client.set_text("a").await,
            client.append_text("a").await,
            client.clear_text().await,
            client.delete_text(1).await,
        ];
        for result in reads.into_iter().chain(writes) {
            let err = result.unwrap_err();
            assert!(matches!(err, Error::Closed), "{err}");
            assert!(err.is_not_sent());
        }
        log.assert_closes(1).await;
    }
}

/// A write without a text field that had to send `_tiStart` first fails
/// with `NoTextField` and sends no `_tiC`.
#[tokio::test]
async fn text_call_without_field_after_its_own_ti_start() {
    let (client, log) = connect_with(Log {
        no_text_field: true,
        ..failed_start(vec![])
    })
    .await;
    let err = client.set_text("a").await.unwrap_err();
    assert!(matches!(err, Error::NoTextField), "{err}");
    assert!(err.is_not_sent());
    settle(&client).await;
    assert_eq!(text_labels(&log), ["_tiStart"]);
    client.close().await.unwrap();
    assert_eq!(close_labels(&log), CLOSE);
    log.assert_closes(1).await;
}

/// A connect future that still waits.
type Connecting = std::pin::Pin<Box<dyn Future<Output = Result<companion::Client, Error>> + Send>>;

/// Starts a connect to a fake device with `log`, with a step limit of 5 s
/// on a paused clock, and polls it for 1 s, in which it must not end.
async fn waiting_connect(log: Log) -> (Connecting, Fake) {
    let (creds, controller) = pair().await;
    let log = Fake::new(log);
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    pause_clock();
    let mut connect: Connecting = Box::pin(async move {
        companion::Client::connect_stream(client_io, &creds, &step_options()).await
    });
    // Own limit: the connect waits for an answer that the device holds.
    let waits = tokio::time::timeout(Duration::from_secs(1), &mut connect).await;
    assert!(waits.is_err(), "the connect ended");
    (connect, log)
}

/// The close messages without the three text names, `_tiStop` and
/// `_touchStop`: the ones of a session whose text registration was not
/// queued.
fn close_before_text() -> Vec<&'static str> {
    close_without(&[
        "_interest -_tiStarted",
        "_interest -_tiStopped",
        "_interest -_tiC",
        "_tiStop",
        "_touchStop",
    ])
}

/// A connect future that is dropped during pair-verify closes the
/// connection at once: the device reads the first pair-verify frame and
/// then the end of the stream.
#[tokio::test]
async fn dropped_connect_during_pair_verify_sends_nothing() {
    let (creds, _controller) = pair().await;
    let (client_io, mut device_io) = tokio::io::duplex(8192);
    // Reads, and never answers.
    let device = tokio::spawn(async move {
        let mut conn = Connection::new();
        let mut frames = Vec::new();
        while let Some(frame) = read_frame(&mut device_io, &mut conn).await {
            frames.push(frame.ty);
        }
        frames
    });
    pause_clock();
    let opts = step_options();
    let mut connect = Box::pin(companion::Client::connect_stream(client_io, &creds, &opts));
    // Own limit: the connect waits for the pair-verify answer.
    let waits = tokio::time::timeout(Duration::from_secs(1), &mut connect).await;
    assert!(waits.is_err(), "the connect ended");
    drop(connect);
    let frames = tokio::time::timeout(WAIT_LIMIT, device)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(frames, [FrameType::PAIR_VERIFY_START]);
}

/// A connect future that is dropped sends the close messages of the state
/// at the drop, and nothing else.
#[tokio::test]
async fn dropped_connect_sends_the_close_messages_of_its_state() {
    let no_ti_stop = close_without(&["_tiStop"]);
    for (name, log, start, close) in [
        // No session: the answer to `_sessionStart` is held.
        (
            "_sessionStart held",
            Log {
                session_start: SessionStartAnswer::Held,
                ..Log::default()
            },
            &START[..],
            Vec::new(),
        ),
        // The text registration is not queued.
        (
            "TVRCSessionStart held",
            Log {
                tv_remote_start: Answer::Held,
                ..Log::default()
            },
            &START[..QUEUED_AT_ONCE],
            close_before_text(),
        ),
        // The `_tiStart` waits: the text session is not started.
        (
            "_tiStart held",
            Log {
                text_start_answers: vec![(1, late_text_start())],
                ..Log::default()
            },
            &START[..],
            no_ti_stop,
        ),
        // Only the power state fetch has no answer.
        (
            "FetchAttentionState silent",
            Log {
                no_attention: true,
                ..Log::default()
            },
            &START[..],
            CLOSE.to_vec(),
        ),
    ] {
        let (connect, log) = waiting_connect(log).await;
        drop(connect);
        log.assert_closes(1).await;
        assert_eq!(labels(&log), [start, close.as_slice()].concat(), "{name}");
        tokio::time::resume();
    }
}

/// A connect future that is dropped right after the background task read
/// the `_sessionStart` answer, with no poll in between, stops the session.
#[tokio::test]
async fn dropped_connect_after_the_task_read_the_session_answer_stops_the_session() {
    let (connect, log) = waiting_connect(Log {
        session_start: SessionStartAnswer::Held,
        tv_remote_start: Answer::Held,
        ..Log::default()
    })
    .await;
    assert_eq!(labels(&log), START[..QUEUED_AT_ONCE]);
    log.lock().unwrap().release(Held::Session);
    // The clock moves only when all tasks wait, so the task has read the
    // answer. The connect future is not polled.
    tokio::time::sleep(Duration::from_secs(1)).await;
    drop(connect);
    log.assert_closes(1).await;
    let close = close_before_text();
    assert_eq!(
        labels(&log),
        [&START[..QUEUED_AT_ONCE], close.as_slice()].concat()
    );
}

/// A `_sessionStart` answer without a `_sid` fails the connect, and the
/// device gets no close message.
#[tokio::test]
async fn session_start_answer_without_id_fails_connect() {
    let (creds, controller) = pair().await;
    let log = Fake::new(Log {
        session_start: SessionStartAnswer::NoId,
        ..Log::default()
    });
    let (client_io, device_io) = tokio::io::duplex(8192);
    spawn_fake(&log, device_session(device_io, controller, log.clone()));
    let opts = options();
    let connect = companion::Client::connect_stream(client_io, &creds, &opts);
    let err = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .err()
        .unwrap();
    assert!(
        matches!(
            err,
            Error::Companion(ratv_companion::Error::InvalidField("_sid"))
        ),
        "{err}"
    );
    log.assert_closes(1).await;
    assert_eq!(labels(&log), START);
}

/// A `_sessionStart` answer that the background task reads after the step
/// limit starts no session, also when the connect future reads it: the
/// connect fails with `Timeout`, and the device gets no close message.
#[tokio::test]
async fn late_session_start_answer_fails_connect() {
    let (connect, log) = waiting_connect(Log {
        session_start: SessionStartAnswer::Held,
        ..Log::default()
    })
    .await;
    // Past the step limit of 5 s, with no poll of the connect future.
    tokio::time::sleep(Duration::from_secs(5)).await;
    log.lock().unwrap().release(Held::Session);
    // The task reads the late answer.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let err = tokio::time::timeout(WAIT_LIMIT, connect)
        .await
        .unwrap()
        .err()
        .unwrap();
    assert!(matches!(err, Error::Timeout), "{err}");
    log.assert_closes(1).await;
    assert_eq!(labels(&log), START);
}

/// `deletionCount` and `insertionText` of each `_tiC` event that the device
/// read.
fn edits(log: &Watched<Log>) -> Vec<(Option<i64>, Option<String>)> {
    let log = log.lock().unwrap();
    let operations = log.text_operations.iter();
    operations.map(|o| (o.delete, o.insert.clone())).collect()
}

/// An entry of [`edits`].
fn edit(delete: Option<i64>, insert: Option<&str>) -> (Option<i64>, Option<String>) {
    (delete, insert.map(str::to_owned))
}

/// Sets the text field of the device, and makes it send a `_tiC` event with
/// the field.
async fn device_field(client: &companion::Client, log: &Watched<Log>, before: &str, after: &str) {
    let payload = {
        let mut log = log.lock().unwrap();
        log.text_field.before = before.into();
        log.text_field.after = after.into();
        DevicePayload::of(&log.text_field)
    };
    device_sends(log, vec![device_event("_tiC", payload)]).await;
    // Its answer comes after the event.
    settle(client).await;
}

/// The reads give the text on both sides of the cursor.
#[tokio::test]
async fn text_reads_with_the_cursor_in_the_middle() {
    let (client, log) = connect_field("ab", "cd").await;
    assert_eq!(client.text().await.unwrap().as_deref(), Some("abcd"));
    let field = client.text_field().await.unwrap().unwrap();
    assert_eq!(field.text_before, "ab");
    assert_eq!(field.text_after, "cd");
    assert_eq!(field.title.as_deref(), Some("Search"));
    assert_eq!(field.secure, Some(false));
    assert_eq!(client.text_field().await.unwrap(), Some(field));
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Each write sends one `_tiC` event with the count and the text of its
/// change, or nothing when there is nothing to change, and makes the same
/// change to the kept field. A write of the library gives no event.
#[tokio::test]
async fn text_writes_send_one_event_each() {
    let (client, log) = connect_field("abc", "").await;
    let mut events = client.events();
    // The kept text is the text of the device after each change.
    let same_text = async |expected: &str| {
        settle(&client).await;
        assert_eq!(log.lock().unwrap().text_field.before, expected);
        assert_eq!(client.text().await.unwrap().as_deref(), Some(expected));
    };

    client.append_text("d").await.unwrap();
    // No device event in between: the count is the one of the kept text.
    client.set_text("x").await.unwrap();
    same_text("x").await;
    client.set_text("abc").await.unwrap();
    client.set_text("de").await.unwrap();
    same_text("de").await;
    client.set_text("hello").await.unwrap();
    client.clear_text().await.unwrap();
    same_text("").await;
    let expected = [
        edit(None, Some("d")),
        edit(Some(4), Some("x")),
        edit(Some(1), Some("abc")),
        edit(Some(3), Some("de")),
        edit(Some(2), Some("hello")),
        edit(Some(5), None),
    ];
    assert_eq!(edits(&log), expected);

    // Nothing to change on an empty field.
    client.append_text("").await.unwrap();
    client.clear_text().await.unwrap();
    client.set_text("").await.unwrap();
    client.delete_text(1).await.unwrap();
    client.delete_text(0).await.unwrap();
    same_text("").await;
    assert_eq!(edits(&log).len(), expected.len());

    // An empty text is set as `clear_text` does it.
    client.append_text("ab").await.unwrap();
    client.append_text("").await.unwrap();
    client.delete_text(0).await.unwrap();
    client.set_text("").await.unwrap();
    same_text("").await;
    let last = [edit(None, Some("ab")), edit(Some(2), None)];
    assert_eq!(edits(&log)[expected.len()..], last);

    assert_eq!(text_events(&mut events), Vec::<Event>::new());
    assert_eq!(text_labels(&log), ["_tiC"; 8]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// `set_text` and `clear_text` count the text on both sides of the cursor,
/// in UTF-16 code units, and leave no text after the cursor in the kept
/// field.
#[tokio::test]
async fn set_and_clear_count_the_whole_text() {
    let (client, log) = connect_field("ab", "cd").await;
    client.set_text("x").await.unwrap();
    assert_eq!(
        kept_text(&client).await,
        kept("x", "", Some("Search"), Some(false))
    );
    device_field(&client, &log, "ab", "cd").await;
    client.clear_text().await.unwrap();
    assert_eq!(
        kept_text(&client).await,
        kept("", "", Some("Search"), Some(false))
    );

    // "a" and an emoji outside the BMP are three code units, "e" with
    // U+0301 is two.
    device_field(&client, &log, "a\u{1F600}", "e\u{301}").await;
    client.set_text("z").await.unwrap();
    device_field(&client, &log, "a\u{1F600}", "e\u{301}").await;
    client.clear_text().await.unwrap();
    settle(&client).await;
    let expected = [
        edit(Some(4), Some("x")),
        edit(Some(4), None),
        edit(Some(5), Some("z")),
        edit(Some(5), None),
    ];
    assert_eq!(edits(&log), expected);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// `delete_text` sends its count as given and removes grapheme clusters
/// before the cursor from the kept text, as the device does. The text after
/// the cursor stays.
#[tokio::test]
async fn delete_text_counts_grapheme_clusters() {
    let (client, log) = connect_field("abc", "").await;
    // The kept text before the cursor is the one of the device.
    let same_text = async |expected: &str| {
        settle(&client).await;
        assert_eq!(log.lock().unwrap().text_field.before, expected);
        let field = client.text_field().await.unwrap().unwrap();
        assert_eq!(field.text_before, expected);
    };
    client.delete_text(1).await.unwrap();
    same_text("ab").await;
    // An emoji of two UTF-16 code units.
    device_field(&client, &log, "a\u{1F600}", "").await;
    client.delete_text(1).await.unwrap();
    same_text("a").await;
    // Two scalar values, one cluster.
    device_field(&client, &log, "ae\u{301}", "").await;
    client.delete_text(1).await.unwrap();
    same_text("a").await;
    // A count above the length.
    device_field(&client, &log, "ab", "cd").await;
    client.delete_text(5).await.unwrap();
    same_text("").await;
    assert_eq!(
        kept_text(&client).await,
        kept("", "cd", Some("Search"), Some(false))
    );
    // No text before the cursor, and a count of 0: nothing is sent.
    client.delete_text(1).await.unwrap();
    device_field(&client, &log, "ab", "cd").await;
    client.delete_text(0).await.unwrap();
    same_text("ab").await;
    let expected = [
        edit(Some(1), None),
        edit(Some(1), None),
        edit(Some(1), None),
        edit(Some(5), None),
    ];
    assert_eq!(edits(&log), expected);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// The high and the low half of `sourceRevision` of each `_tiC` event that
/// the device read. Fails when an event has no `sourceRevision`, or when
/// one of its two flags is not false.
fn revisions(log: &Watched<Log>) -> Vec<(u32, u32)> {
    let log = log.lock().unwrap();
    let operations = log.text_operations.iter();
    operations
        .map(|o| {
            assert_eq!(o.explicit_autofill, Some(false));
            assert_eq!(o.autofill, Some(false));
            let revision = o.revision.unwrap().cast_unsigned();
            let low = u32::try_from(revision & 0xFFFF_FFFF).unwrap();
            (u32::try_from(revision >> 32).unwrap(), low)
        })
        .collect()
}

/// `sourceRevision` has the same high half, which is not 0, in each event
/// of the process, and a low half that grows. Other tests of the process
/// can take values in between.
#[tokio::test]
async fn source_revision_has_one_epoch_and_grows() {
    let (first, first_log) = connect().await;
    let (second, second_log) = connect().await;
    first.append_text("a").await.unwrap();
    first.set_text("b").await.unwrap();
    settle(&first).await;
    second.append_text("c").await.unwrap();
    settle(&second).await;
    let [(epoch, one), (same, two)]: [_; 2] = revisions(&first_log).try_into().unwrap();
    let [(other, three)]: [_; 1] = revisions(&second_log).try_into().unwrap();
    assert_ne!(epoch, 0);
    assert_eq!((same, other), (epoch, epoch));
    assert!(one < two && two < three, "{one} {two} {three}");
    first.close().await.unwrap();
    second.close().await.unwrap();
    first_log.assert_closes(1).await;
    second_log.assert_closes(1).await;
}

/// A write that does not fit in the outbox fails with `QueueFull`, and the
/// kept field stays.
#[tokio::test]
async fn text_write_with_full_outbox_keeps_the_field() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    for result in [
        client.append_text("p").await,
        client.set_text("x").await,
        client.clear_text().await,
        client.delete_text(1).await,
    ] {
        let err = result.unwrap_err();
        assert!(matches!(err, Error::QueueFull), "{err}");
        assert!(err.is_not_sent());
    }
    assert_eq!(client.text().await.unwrap().as_deref(), Some("hel"));
    unblock_writes(&blocked);
    settle_full(&client).await;
    assert_eq!(text_labels(&log), [""; 0]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Writes from two tasks at the same time give two events, and the count of
/// the second one fits the text after the first one.
#[tokio::test]
async fn text_writes_from_two_tasks_are_whole_steps() {
    let (client, log) = connect_field("hello", "").await;
    let append = tokio::spawn({
        let client = client.clone();
        async move { client.append_text("!").await }
    });
    let clear = tokio::spawn({
        let client = client.clone();
        async move { client.clear_text().await }
    });
    for task in [append, clear] {
        let result = tokio::time::timeout(WAIT_LIMIT, task).await.unwrap();
        result.unwrap().unwrap();
    }
    settle(&client).await;
    let edits = edits(&log);
    let (append, clear) = (edit(None, Some("!")), |count| edit(Some(count), None));
    let text = if edits == [append.clone(), clear(6)] {
        ""
    } else {
        assert_eq!(edits, [clear(5), append]);
        "!"
    };
    assert_eq!(log.lock().unwrap().text_field.before, text);
    assert_eq!(client.text().await.unwrap().as_deref(), Some(text));
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// `{:?}` of a client with a kept text field shows only that a field is
/// kept: no text, no title and no byte of the session UUID. After the close
/// the text state is gone.
#[tokio::test]
async fn debug_of_client_shows_no_text_field_content() {
    let (client, log) = connect_with(Log {
        text_field: DeviceText {
            before: "typed secret".into(),
            after: "after it".into(),
            title: "Field name".into(),
            secure: true,
        },
        ..Log::default()
    })
    .await;
    let field = client.text_field().await.unwrap().unwrap();
    assert_eq!(field.text_before, "typed secret");
    assert_eq!(field.title.as_deref(), Some("Field name"));
    assert_eq!(field.secure, Some(true));
    // The text state shows only whether a field is kept, see `field_kept`,
    // so it has no byte of the session UUID.
    let hidden = ["typed secret", "after it", "Field name"];
    let assert_hidden = |text: &str| {
        for hidden in hidden {
            assert!(!text.contains(hidden), "{hidden}: {text}");
        }
    };
    assert!(field_kept(&client));
    assert_hidden(&format!("{client:?}"));
    assert_hidden(&format!("{field:?}"));
    #[cfg(feature = "mrp")]
    {
        let tv = ratv::AppleTv::from_clients(Some(client.clone()), None, &options()).unwrap();
        assert_hidden(&format!("{tv:?}"));
    }

    client.close().await.unwrap();
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(reason.is_none(), "{reason:?}");
    assert!(!field_kept(&client));
    assert_hidden(&format!("{client:?}"));
    let err = client.text_field().await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
}

/// The app request that `app_details` sends for the index `start`.
fn app_range(start: &str) -> AppRequest {
    AppRequest::Range {
        start: start.to_owned(),
        count: "1".to_owned(),
    }
}

/// True for a Companion error that names `AppInfos`.
fn names_app_infos(err: &Error) -> bool {
    matches!(
        err,
        Error::Companion(ratv_companion::Error::InvalidField("AppInfos"))
    )
}

/// `app_details` sends one request for one app, and reads the app with its
/// image, type and genre and the number of apps. An index at or past the end
/// gives no app. `apps` on the same connection has its answer without them.
#[tokio::test]
async fn app_details_reads_one_app() {
    let (client, log) = connect().await;
    let details = client.app_details(0).await.unwrap();
    assert_eq!(log.lock().unwrap().app_requests, [app_range("0")]);
    assert_eq!(details.total, 2);
    let app = details.app.unwrap();
    assert_eq!(app.bundle_id, "com.netflix.Netflix");
    assert_eq!(app.name, "Netflix");
    assert_eq!(app.image.as_deref(), Some(&DEFAULT_APP_IMAGE[..]));
    assert_eq!((app.app_type, app.genre), (Some(2), Some(17)));

    // The app with only a name.
    let details = client.app_details(1).await.unwrap();
    assert_eq!(details.total, 2);
    let app = details.app.unwrap();
    assert_eq!(app.bundle_id, "com.apple.TVSettings");
    assert_eq!(app.name, "Settings");
    assert_eq!((app.image, app.app_type, app.genre), (None, None, None));

    for index in [2, u32::MAX] {
        let details = client.app_details(index).await.unwrap();
        assert_eq!(details.app, None, "{index}");
        assert_eq!(details.total, 2, "{index}");
    }

    let apps = client.apps().await.unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].bundle_id, "com.netflix.Netflix");
    assert_eq!(apps[0].name, "Netflix");
    for app in apps {
        assert_eq!((app.image, app.app_type, app.genre), (None, None, None));
    }
    assert_eq!(
        log.lock().unwrap().app_requests,
        [
            app_range("0"),
            app_range("1"),
            app_range("2"),
            app_range("4294967295"),
            AppRequest::EmptyContent,
        ]
    );
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Two `app_details` calls at the same time get their own app each.
#[tokio::test]
async fn app_details_calls_at_once() {
    let (client, log) = connect().await;
    let (first, second) = tokio::join!(client.app_details(0), client.app_details(1));
    assert_eq!(first.unwrap().app.unwrap().name, "Netflix");
    assert_eq!(second.unwrap().app.unwrap().name, "Settings");
    assert_eq!(log.lock().unwrap().app_requests.len(), 2);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An answer that `app_details` cannot read fails the call with a Companion
/// error that names `AppInfos`. The connection stays open, and no other
/// request is sent.
#[tokio::test]
async fn app_details_answer_that_cannot_be_read() {
    let (client, log) = connect().await;
    // The answer in the form of `apps`.
    log.lock().unwrap().app_fetch = AppFetch::Names;
    let err = client.app_details(0).await.unwrap_err();
    assert!(names_app_infos(&err), "{err}");
    assert_eq!(log.lock().unwrap().app_requests, [app_range("0")]);
    assert_eq!(client.apps().await.unwrap()[0].name, "Netflix");

    log.lock().unwrap().app_fetch = AppFetch::TwoEntries;
    let err = client.app_details(0).await.unwrap_err();
    assert!(names_app_infos(&err), "{err}");
    assert_eq!(log.lock().unwrap().app_requests.len(), 3);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An error answer to `app_details` is returned. The request is not sent
/// again in another form.
#[tokio::test]
async fn app_details_error_answer_has_no_fallback() {
    let (client, log) = connect().await;
    log.lock().unwrap().app_fetch = AppFetch::Error;
    let err = client.app_details(0).await.unwrap_err();
    assert!(
        matches!(
            err,
            Error::Companion(ratv_companion::Error::Device { code: -6705, .. })
        ),
        "{err}"
    );
    assert_eq!(log.lock().unwrap().app_requests, [app_range("0")]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// `app_details` without an answer fails with `NoAnswer`, after one request.
#[tokio::test]
async fn app_details_without_answer() {
    // The timeout of this connection is 100 ms.
    let (client, log, _blocked) = connect_gated().await;
    log.lock().unwrap().app_fetch = AppFetch::Silent;
    let err = client.app_details(0).await.unwrap_err();
    assert!(
        matches!(err, Error::NoAnswer("FetchLaunchableApplicationsEvent")),
        "{err}"
    );
    assert_eq!(log.lock().unwrap().app_requests, [app_range("0")]);
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An answer to `app_details` above the frame limit closes the connection:
/// the call fails with `Disconnected`, and `closed` gives the frame too
/// large error.
#[tokio::test]
async fn app_details_answer_above_the_frame_limit() {
    let mut apps = default_apps();
    apps[0].image = Some(vec![0; 2 << 20]);
    let (client, log) = connect_with(Log {
        apps: Some(apps),
        ..Log::default()
    })
    .await;
    let err = client.app_details(0).await.unwrap_err();
    assert!(matches!(err, Error::Disconnected), "{err}");
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        reason.as_deref().is_some_and(Error::is_too_large),
        "{reason:?}"
    );
    log.no_close_check("the client closes while the device writes the frame");
}

/// `app_details` with a full outbox fails with `QueueFull` and sends
/// nothing. After `close` it fails with `Closed`.
#[tokio::test]
async fn app_details_not_queued_sends_nothing() {
    let (client, log, blocked) = connect_gated().await;
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = client.app_details(0).await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle_full(&client).await;
    assert_eq!(log.lock().unwrap().app_requests, []);
    client.close().await.unwrap();
    let err = client.app_details(0).await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().app_requests, []);
}

/// `AppleTv::app_details` gives the app of the Companion client.
#[cfg(feature = "mrp")]
#[tokio::test]
async fn apple_tv_app_details() {
    let (tv, log) = apple_tv_with(Log::default()).await;
    let details = tv.app_details(0).await.unwrap();
    assert_eq!(details.total, 2);
    let app = details.app.unwrap();
    assert_eq!(app.bundle_id, "com.netflix.Netflix");
    assert_eq!(app.image.as_deref(), Some(&DEFAULT_APP_IMAGE[..]));
    tv.close().await.unwrap();
    log.assert_closes(1).await;
}

/// An entry of `Log::launches`.
fn launch(request: &'static str, target: &str) -> (&'static str, String) {
    (request, target.to_owned())
}

/// `launch_app` sends `LaunchApp` with the bundle id as given and no
/// `_launchApp`. The device takes each bundle id, so the call returns `Ok`
/// also for an app that the device does not have.
#[tokio::test]
async fn launch_app_sends_launch_app() {
    let (client, log) = connect().await;
    // In the app list, not in the app list, and empty.
    let ids = ["com.netflix.Netflix", "com.example.none", ""];
    for id in ids {
        client.launch_app(id).await.unwrap();
    }
    assert_eq!(
        log.lock().unwrap().launches,
        ids.map(|id| launch("LaunchApp", id))
    );
    client.close().await.unwrap();
    let err = client.launch_app("com.netflix.Netflix").await.unwrap_err();
    assert!(matches!(err, Error::Closed), "{err}");
    log.assert_closes(1).await;
    assert_eq!(log.lock().unwrap().launches.len(), 3);
}

/// `open_url` sends `_launchApp` and no `LaunchApp`.
#[tokio::test]
async fn open_url_sends_the_legacy_request() {
    let (client, log) = connect().await;
    client.open_url("https://example.com").await.unwrap();
    assert_eq!(
        log.lock().unwrap().launches,
        [launch("_launchApp", "https://example.com")]
    );
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// A device without a handler for `LaunchApp` gets `_launchApp` after it,
/// and only `_launchApp` for later calls. An app that `_launchApp` refuses
/// gives the error of the device.
#[tokio::test]
async fn launch_app_falls_back_to_the_legacy_request() {
    let (client, log) = connect().await;
    log.lock().unwrap().launch_app = LaunchAppAnswer::Refuse;
    client.launch_app("com.netflix.Netflix").await.unwrap();
    client.launch_app("com.apple.TVSettings").await.unwrap();
    match client.launch_app("missing").await.unwrap_err() {
        Error::Companion(ratv_companion::Error::Device {
            code,
            domain,
            message,
            ..
        }) => {
            assert_eq!(code, 4);
            assert_eq!(domain, "FBSOpenApplicationServiceErrorDomain");
            assert_eq!(message, "");
        }
        other => panic!("unexpected {other}"),
    }
    assert_eq!(
        log.lock().unwrap().launches,
        [
            launch("LaunchApp", "com.netflix.Netflix"),
            launch("_launchApp", "com.netflix.Netflix"),
            launch("_launchApp", "com.apple.TVSettings"),
            launch("_launchApp", "missing"),
        ]
    );
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// The fallback of `launch_app` to `_launchApp` also gives the error of an
/// unknown app in the call that falls back.
#[tokio::test]
async fn launch_app_fallback_returns_the_legacy_error() {
    let (client, log) = connect().await;
    log.lock().unwrap().launch_app = LaunchAppAnswer::Refuse;
    let err = client.launch_app("missing").await.unwrap_err();
    assert!(
        matches!(
            &err,
            Error::Companion(ratv_companion::Error::Device { code: 4, domain, .. })
                if domain == "FBSOpenApplicationServiceErrorDomain"
        ),
        "{err}"
    );
    assert_eq!(
        log.lock().unwrap().launches,
        [
            launch("LaunchApp", "missing"),
            launch("_launchApp", "missing")
        ]
    );
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// Another error answer to `LaunchApp` is returned, and `_launchApp` is not
/// sent, also not by the next call.
#[tokio::test]
async fn launch_app_error_answer_has_no_fallback() {
    let (client, log) = connect().await;
    log.lock().unwrap().launch_app = LaunchAppAnswer::Error;
    for _ in 0..2 {
        let err = client.launch_app("com.netflix.Netflix").await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::Companion(ratv_companion::Error::Device { code: -6727, .. })
            ),
            "{err}"
        );
    }
    assert_eq!(
        log.lock().unwrap().launches,
        [(); 2].map(|()| launch("LaunchApp", "com.netflix.Netflix"))
    );
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// `LaunchApp` without an answer fails with `NoAnswer`, and `_launchApp` is
/// not sent.
#[tokio::test]
async fn launch_app_without_answer_has_no_fallback() {
    // The timeout of this connection is 100 ms.
    let (client, log, _blocked) = connect_gated().await;
    log.lock().unwrap().launch_app = LaunchAppAnswer::Silent;
    let err = client.launch_app("com.netflix.Netflix").await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("LaunchApp")), "{err}");
    assert_eq!(
        log.lock().unwrap().launches,
        [launch("LaunchApp", "com.netflix.Netflix")]
    );
    client.close().await.unwrap();
    log.assert_closes(1).await;
}

/// When `_launchApp` of the fallback does not fit in the outbox,
/// `launch_app` fails with `QueueFull`, and `is_not_sent` is true though
/// `LaunchApp` was sent.
#[tokio::test]
async fn launch_app_fallback_not_queued() {
    let (client, log, blocked) = connect_gated().await;
    pause_clock();
    {
        let mut log = log.lock().unwrap();
        log.launch_app = LaunchAppAnswer::Refuse;
        log.hold_launch_app = true;
    }
    // Boxed, so that its borrow of `client` ends when it is awaited.
    let mut call = Box::pin(client.launch_app("com.netflix.Netflix"));
    // Sends `LaunchApp`. The call is not polled again here after the device
    // has read it.
    tokio::select! {
        biased;
        () = log.wait(|l| !l.launches.is_empty()) => {}
        result = &mut call => panic!("launch ended before the device read it: {result:?}"),
    }
    log.lock().unwrap().send_launch_app = true;
    // The client reads the answer to `LaunchApp` before the writes are
    // blocked: it does not read while a write waits.
    settle(&client).await;
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = tokio::time::timeout(WAIT_LIMIT, call)
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle_full(&client).await;
    assert_eq!(
        log.lock().unwrap().launches,
        [launch("LaunchApp", "com.netflix.Netflix")]
    );
    drop(client);
    log.assert_closes(1).await;
}

/// A fake device with the source version `version` that reported the
/// caption state `captions` at connect.
fn captions_log(version: Option<&'static str>, captions: Option<bool>) -> Log {
    Log {
        source_version: version.map(|version| Value::Str(version.into())),
        now_playing_captions: captions,
        ..Log::default()
    }
}

/// `CaptionsEnabled` of each `ToggleCaptions` request that the device got,
/// or `Value::Null` for a request without the key.
fn caption_requests(log: &Watched<Log>) -> Vec<Value<'static>> {
    let log = log.lock().unwrap();
    let state = |content: &Value<'static>| {
        let state = content.get("CaptionsEnabled");
        state.cloned().unwrap_or(Value::Null)
    };
    log.toggle_captions.iter().map(state).collect()
}

fn yes_no(text: &'static str) -> Value<'static> {
    Value::Str(text.into())
}

/// Waits until the now playing value of `client` has this caption state.
async fn wait_for_captions(client: &companion::Client, captions: bool) {
    let mut playing = client.now_playing();
    let wait = playing.wait_for(|np| np.captions_enabled == Some(captions));
    tokio::time::timeout(WAIT_LIMIT, wait)
        .await
        .unwrap()
        .unwrap();
}

/// `toggle_captions` sends the request `ToggleCaptions` to a device with
/// the source version "600.20" or later or with none, and media control
/// command 13 to an older device.
#[tokio::test]
async fn toggle_captions_uses_the_form_of_the_device() {
    for (version, request) in [(Some("715.2"), true), (Some("600.3"), false), (None, true)] {
        let (client, log) = connect_with(captions_log(version, Some(false))).await;
        client.toggle_captions().await.unwrap();
        client.close().await.unwrap();
        log.assert_closes(1).await;
        let (requests, commands): (&[_], &[_]) = if request {
            (&[yes_no("YES")], &[])
        } else {
            (&[], &[(13, MediaForm::Status)])
        };
        assert_eq!(caption_requests(&log), requests, "{version:?}");
        assert_eq!(media_commands(&log), commands, "{version:?}");
    }
}

/// The form belongs to one connection: a new connection reads the source
/// version again.
#[tokio::test]
async fn new_connection_gets_its_own_captions_form() {
    let (creds, controller) = pair().await;
    let log = Fake::new(captions_log(None, Some(false)));
    for version in ["550.1", "715.2"] {
        log.lock().unwrap().source_version = Some(Value::Str(version.into()));
        let (client_io, device_io) = tokio::io::duplex(8192);
        spawn_fake(
            &log,
            device_session(device_io, controller.clone(), log.clone()),
        );
        let client = companion::Client::connect_stream(client_io, &creds, &options())
            .await
            .unwrap();
        client.toggle_captions().await.unwrap();
        client.close().await.unwrap();
        let requests = usize::from(version == "715.2");
        assert_eq!(caption_requests(&log).len(), requests, "{version}");
    }
    log.assert_closes(2).await;
    assert_eq!(media_commands(&log), [(13, MediaForm::Status)]);
    assert_eq!(caption_requests(&log), [yes_no("YES")]);
}

/// The captions request has the other state than the now playing value,
/// as the string "YES" or "NO". The call does not change the value: it
/// follows the now playing event of the device, and two calls before that
/// event send the same state.
#[tokio::test]
async fn toggle_captions_sends_the_wanted_state() {
    let (client, log) = connect_with(captions_log(Some("715.2"), Some(false))).await;
    let captions = || client.now_playing().borrow().captions_enabled;
    client.toggle_captions().await.unwrap();
    assert_eq!(captions(), Some(false));
    client.toggle_captions().await.unwrap();
    assert_eq!(captions(), Some(false));
    assert_eq!(caption_requests(&log), [yes_no("YES"), yes_no("YES")]);

    log.lock().unwrap().captions_events.push(true);
    wait_for_captions(&client, true).await;
    client.toggle_captions().await.unwrap();
    assert_eq!(captions(), Some(true));
    log.lock().unwrap().captions_events.push(false);
    wait_for_captions(&client, false).await;

    client.close().await.unwrap();
    log.assert_closes(1).await;
    let requests = [yes_no("YES"), yes_no("YES"), yes_no("NO")];
    assert_eq!(caption_requests(&log), requests);
    // Each request has only the one key.
    for content in &log.lock().unwrap().toggle_captions {
        assert_eq!(content.as_dict().map(<[_]>::len), Some(1));
    }
    assert_eq!(media_commands(&log), []);
}

/// Without a caption state from the device, the captions request is not
/// sent: the call fails with `CaptionsUnknown`.
#[tokio::test]
async fn toggle_captions_without_a_caption_state_sends_nothing() {
    let (client, log) = connect_with(captions_log(Some("715.2"), None)).await;
    assert_eq!(client.now_playing().borrow().captions_enabled, None);
    let err = client.toggle_captions().await.unwrap_err();
    assert!(matches!(err, Error::CaptionsUnknown), "{err}");
    assert!(err.is_not_sent());
    assert!(!err.is_transient());
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(caption_requests(&log), []);
    assert_eq!(media_commands(&log), []);
    assert_eq!(count_of(&log, "_mcc"), 0);
}

/// An older device gets media control command 13 with the setting 4, in
/// the media control form of the connection, also without a caption state.
/// The library sends no command 12.
#[tokio::test]
async fn toggle_captions_sends_command_13_to_an_older_device() {
    for (form, key) in [
        (MediaForm::Legacy, "_mcs"),
        (MediaForm::Status, "MediaCaptionSetting"),
    ] {
        let (client, log) = connect_with(Log {
            source_version: Some(Value::Str("550.1".into())),
            ..log_in(form)
        })
        .await;
        assert_eq!(client.now_playing().borrow().captions_enabled, None);
        client.toggle_captions().await.unwrap();
        client.close().await.unwrap();
        log.assert_closes(1).await;
        assert_eq!(media_commands(&log), [(13, form)], "{form:?}");
        let settings = [Some((key, Value::Int(4)))];
        assert_eq!(log.lock().unwrap().caption_settings, settings, "{form:?}");
        assert_eq!(caption_requests(&log), [], "{form:?}");
        let other = match form {
            MediaForm::Legacy => "MediaControlCommand",
            MediaForm::Status => "_mcc",
        };
        assert_eq!(count_of(&log, other), 0, "{form:?}");
    }
}

/// `media` sends the caption setting of the caller with command 13.
#[tokio::test]
async fn media_sends_the_caption_setting() {
    use companion::{CaptionSetting, MediaControl};

    for (form, key) in [
        (MediaForm::Legacy, "_mcs"),
        (MediaForm::Status, "MediaCaptionSetting"),
    ] {
        let (client, log) = connect_in(form).await;
        let command = MediaControl::SetCaptionSettings(CaptionSetting::AlwaysOn);
        client.media(command).await.unwrap();
        client.close().await.unwrap();
        log.assert_closes(1).await;
        assert_eq!(media_commands(&log), [(13, form)], "{form:?}");
        let settings = [Some((key, Value::Int(2)))];
        assert_eq!(log.lock().unwrap().caption_settings, settings, "{form:?}");
    }
}

/// On a closed connection the call fails with `Closed`, in both forms, also
/// when the caption state is not known.
#[tokio::test]
async fn toggle_captions_after_close_sends_nothing() {
    for version in ["715.2", "550.1"] {
        let (client, log) = connect_with(captions_log(Some(version), None)).await;
        client.close().await.unwrap();
        let err = client.toggle_captions().await.unwrap_err();
        assert!(matches!(err, Error::Closed), "{version}: {err}");
        log.assert_closes(1).await;
        assert_eq!(caption_requests(&log), [], "{version}");
        assert_eq!(media_commands(&log), [], "{version}");
    }
}

/// True for the error answer of a device that has no handler for a request.
const fn is_no_handler(err: &Error) -> bool {
    matches!(
        err,
        Error::Companion(ratv_companion::Error::Device { code: 58_822, .. })
    )
}

/// An error answer of the device is the error of the call. The call is not
/// sent again in the other form.
#[tokio::test]
async fn failed_toggle_captions_has_no_fallback() {
    let (client, log) = connect_with(Log {
        toggle_captions_answer: CaptionsAnswer::Error,
        ..captions_log(Some("715.2"), Some(false))
    })
    .await;
    let err = client.toggle_captions().await.unwrap_err();
    assert!(is_no_handler(&err), "{err}");
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(caption_requests(&log), [yes_no("YES")]);
    assert_eq!(media_commands(&log), []);

    let (client, log) = connect_with(Log {
        caption_command_error: true,
        ..captions_log(Some("550.1"), Some(false))
    })
    .await;
    let err = client.toggle_captions().await.unwrap_err();
    assert!(is_no_handler(&err), "{err}");
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(media_commands(&log), [(13, MediaForm::Status)]);
    assert_eq!(caption_requests(&log), []);
}

/// A `ToggleCaptions` without an answer fails with `NoAnswer` and counts
/// as a silent timeout: with one allowed, the connection closes.
#[tokio::test]
async fn toggle_captions_without_answer_is_a_silent_timeout() {
    let log = Log {
        toggle_captions_answer: CaptionsAnswer::Silent,
        ..captions_log(Some("715.2"), Some(false))
    };
    let (client, log) = connect_short(log, 1).await;
    let err = client.toggle_captions().await.unwrap_err();
    assert!(matches!(err, Error::NoAnswer("ToggleCaptions")), "{err}");
    assert!(!err.is_not_sent());
    let reason = tokio::time::timeout(WAIT_LIMIT, client.closed())
        .await
        .unwrap();
    assert!(
        matches!(reason.as_deref(), Some(Error::NoAnswer("requests"))),
        "{reason:?}"
    );
    log.assert_closes(1).await;
    assert_eq!(caption_requests(&log), [yes_no("YES")]);
    assert_eq!(media_commands(&log), []);
}

/// With a full outbox the call fails with `QueueFull` and the device gets
/// no `ToggleCaptions`.
#[tokio::test]
async fn toggle_captions_not_queued_sends_nothing() {
    let log = Fake::new(captions_log(Some("715.2"), Some(false)));
    let mut opts = options();
    opts.max_silent_timeouts = 0;
    let (client, log, blocked) = connect_gated_options(log, opts).await;
    block_writes(&client, &blocked).await;
    fill_outbox(&client).await;
    let err = client.toggle_captions().await.unwrap_err();
    assert!(matches!(err, Error::QueueFull), "{err}");
    assert!(err.is_not_sent());
    unblock_writes(&blocked);
    settle_full(&client).await;
    client.close().await.unwrap();
    log.assert_closes(1).await;
    assert_eq!(caption_requests(&log), []);
}
