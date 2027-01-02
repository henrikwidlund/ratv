//! End-to-end tests of `AppleTv` against a fake MRP device and a fake
//! Companion device at the same time.

#![allow(
    clippy::unwrap_used,
    clippy::disallowed_methods,
    reason = "fake devices may panic and write without a time limit"
)]

// Each fake is in its own module, so equal names do not clash. The tests are
// in a child module, which can use the private items of both.
#[allow(
    dead_code,
    unused_imports,
    reason = "each test file uses only some of these"
)]
mod mrp_device {
    include!("support/mrp_device.rs");

    mod companion_device {
        include!("support/companion_device.rs");

        mod tests {
            use ratv::mrp::Command;
            use ratv::{AppleTv, Endpoints};

            use super::super as mrp;
            use super::{self as companion, listen};

            type MrpLog = mrp::Watched<mrp::Log>;
            type CompanionLog = companion::Watched<companion::Log>;

            /// MRP and Companion devices that accept the same credentials.
            async fn connect(
                configure: impl FnOnce(&mut mrp::Log),
            ) -> (mrp::Fake, companion::Fake, AppleTv) {
                connect_with(configure, &mrp::options()).await
            }

            /// Fails unless the fakes recorded exactly these MRP commands,
            /// Companion key events and Companion media commands.
            fn assert_sent(
                mrp_log: &MrpLog,
                comp_log: &CompanionLog,
                commands: &[Command],
                hid: &[(i64, i64)],
                media: &[i64],
            ) {
                let commands: Vec<i32> = commands.iter().map(|&c| c as i32).collect();
                assert_eq!(mrp_log.lock().unwrap().commands, commands);
                companion::assert_sent(comp_log, hid, media);
            }

            /// [`connect`] with these options.
            async fn connect_with(
                configure: impl FnOnce(&mut mrp::Log),
                options: &ratv::ClientOptions,
            ) -> (mrp::Fake, companion::Fake, AppleTv) {
                let device = mrp::start_device().await;
                configure(&mut device.log.lock().unwrap());
                let comp_log = companion::Fake::default();
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(
                    Some(comp_addr),
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), options)
                    .await
                    .unwrap();
                (device.log, comp_log, tv)
            }

            /// `AppleTv::connect`, `connect_missing` and `pair` with a time
            /// limit of zero fail before they connect, also when all
            /// protocols are open. So do the two connect calls with an
            /// empty AirPlay password.
            #[tokio::test]
            async fn zero_time_limits_are_refused() {
                use std::time::Duration;

                use ratv::{Argument, ClientOptions, Error, PairOptions};

                type Change = fn(&mut ClientOptions);

                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = listener.local_addr().unwrap();
                let endpoints = Endpoints::new(Some(addr), Some(addr));
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                let credentials = mrp::credentials();
                let cases: [(Change, Argument); 5] = [
                    (|o| o.timeout = Duration::ZERO, Argument::Timeout),
                    (
                        |o| o.connect_timeout = Some(Duration::ZERO),
                        Argument::ConnectTimeout,
                    ),
                    (
                        |o| o.stall_timeout = Some(Duration::ZERO),
                        Argument::StallTimeout,
                    ),
                    (|o| o.write_timeout = Duration::ZERO, Argument::WriteTimeout),
                    (
                        |o| o.airplay_password = Some(ratv::SecretString::from("")),
                        Argument::Password,
                    ),
                ];
                for (change, argument) in cases {
                    let mut options = mrp::options();
                    change(&mut options);
                    for endpoints in [endpoints, Endpoints::default()] {
                        match AppleTv::connect(&endpoints, &credentials, &options).await {
                            Err(Error::InvalidArgument(a)) => assert_eq!(a, argument),
                            Err(other) => panic!("{other}"),
                            Ok(_) => panic!("connected"),
                        }
                    }
                    match tv.connect_missing(&endpoints, &credentials, &options).await {
                        Err(Error::InvalidArgument(a)) => assert_eq!(a, argument),
                        other => panic!("{other:?}"),
                    }
                }
                let mut pair_options = PairOptions::default();
                pair_options.timeout = Duration::ZERO;
                match ratv::pair(&endpoints, &pair_options).await {
                    Err(Error::InvalidArgument(Argument::Timeout)) => {}
                    other => panic!("{other:?}"),
                }
                // Checked before the endpoints.
                match ratv::pair(&Endpoints::default(), &pair_options).await {
                    Err(Error::InvalidArgument(Argument::Timeout)) => {}
                    other => panic!("{other:?}"),
                }
                let mut pair_options = PairOptions::default();
                pair_options.name = "TV\nX".into();
                for endpoints in [endpoints, Endpoints::default()] {
                    match ratv::pair(&endpoints, &pair_options).await {
                        Err(Error::InvalidArgument(Argument::Name)) => {}
                        other => panic!("{other:?}"),
                    }
                }
                let accept = listener.accept();
                // Own limit: a connect that must not come. A connect by the
                // calls above is done before they return, so this finds it.
                let accepted = tokio::time::timeout(Duration::from_millis(50), accept).await;
                assert!(accepted.is_err(), "connected");
                // Valid options with all protocols open give `None`.
                let options = mrp::options();
                let none = tv.connect_missing(&endpoints, &credentials, &options).await;
                assert!(none.unwrap().is_none());
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
            }

            /// The command list comes with the 404 answer to `BeginRewind`. It
            /// lists `SkipBackward` but not `BeginRewind`, so the rewind skips
            /// back over MRP instead of using Companion.
            #[tokio::test]
            async fn rewind_skips_when_commands_come_late() {
                let (mrp_log, comp_log, tv) = connect(|l| l.late_commands = true).await;
                tv.begin_rewind().await.unwrap();
                // The skip was done, so the end sends nothing.
                tv.end_rewind().await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_eq!(
                    mrp_log.lock().unwrap().commands,
                    [Command::BeginRewind as i32, Command::SkipBackward as i32]
                );
                assert_eq!(comp_log.lock().unwrap().media, []);
            }

            /// `closed_protocol` waits only on protocols that are open, while
            /// `closed` returns at once for a protocol that closed before.
            #[tokio::test]
            async fn closed_protocol_skips_closed_protocol() {
                use std::time::Duration;

                use ratv::Protocol;

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.mrp().unwrap().close().await.unwrap();
                let reason = tokio::time::timeout(mrp::WAIT_LIMIT, tv.closed())
                    .await
                    .unwrap();
                assert!(reason.is_none(), "{reason:?}");
                let end = tv.closed_protocol();
                // Own limit: an end that must not come. The closed MRP would
                // end it at once, so a short wait finds it.
                let waited = tokio::time::timeout(Duration::from_millis(100), end).await;
                assert!(waited.is_err());
                let close = async {
                    tv.companion().unwrap().close().await.unwrap();
                };
                // `biased` polls `closed_protocol` first, so it waits before
                // the close starts.
                let both = async { tokio::join!(biased; tv.closed_protocol(), close) };
                let (closed, ()) = tokio::time::timeout(mrp::WAIT_LIMIT, both).await.unwrap();
                let (protocol, reason) = closed.unwrap();
                assert_eq!(protocol, Protocol::Companion);
                assert!(reason.is_none(), "{reason:?}");
                assert_graceful(&mrp_log, &comp_log).await;
            }

            /// `key` sends `Key::Screensaver` over Companion. The device does
            /// not answer it, so down and up are only queued, and Companion
            /// stays open.
            #[tokio::test]
            async fn screensaver_key_does_not_wait() {
                use std::time::Duration;

                use ratv::{Key, Protocol};

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                for down in [true, false] {
                    // Own limit: shorter than the request timeout. A call that
                    // waits for the answer that never comes would end it.
                    let sent = tokio::time::timeout(
                        Duration::from_secs(1),
                        tv.key(Key::Screensaver, down),
                    )
                    .await;
                    sent.unwrap().unwrap();
                }
                comp_log.wait(|l| l.hid.len() >= 2).await;
                assert_eq!(comp_log.lock().unwrap().hid, [(11, 1), (11, 2)]);
                tv.press(Key::Select).await.unwrap();
                assert!(tv.is_open(Protocol::Companion));
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
            }

            /// With both protocols open, `Key::Mute` goes over Companion.
            #[tokio::test]
            async fn mute_key_uses_companion() {
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.press(ratv::Key::Mute).await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[(18, 1), (18, 2)], &[]);
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
            }

            /// `control_center` needs Companion: after Companion closed it
            /// fails with `Closed` and sends nothing over the open MRP.
            #[tokio::test]
            async fn control_center_does_not_use_mrp() {
                use ratv::{Error, Protocol};

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.companion().unwrap().close().await.unwrap();
                assert!(!tv.is_open(Protocol::Companion));
                assert!(tv.is_open(Protocol::Mrp));
                let err = tv.control_center().await.unwrap_err();
                assert!(matches!(err, Error::Closed), "{err}");
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[], &[]);
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
            }

            /// `control_center` is a key call: it ends the chain of seeks
            /// while paused, so the next skip starts from the report. The
            /// fake MRP device does not change its position of 100 s.
            #[tokio::test]
            async fn control_center_ends_paused_skip_chain() {
                use ratv::mrp::PlaybackState;

                let device = mrp::start_device().await;
                device.log.lock().unwrap().paused = true;
                let comp_log = companion::Fake::new(companion::Log {
                    paused: true,
                    ..companion::Log::default()
                });
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(
                    Some(comp_addr),
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                let mut np = tv.now_playing();
                let paused = np.wait_for(|n| n.state == Some(PlaybackState::Paused));
                tokio::time::timeout(mrp::WAIT_LIMIT, paused)
                    .await
                    .unwrap()
                    .unwrap();
                tv.skip(10.0).await.unwrap();
                tv.skip(10.0).await.unwrap();
                tv.control_center().await.unwrap();
                tv.skip(10.0).await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&device.log, &comp_log).await;
                let seek = Command::SeekToPlaybackPosition;
                assert_sent(
                    &device.log,
                    &comp_log,
                    &[seek, seek, seek],
                    &[(19, 1), (19, 2)],
                    &[],
                );
                let log = device.log.lock().unwrap();
                assert_eq!(log.seeks, [110.0, 120.0, 110.0]);
                assert_eq!(log.buttons, []);
            }

            /// `swipe_direction` is a touch call: it ends the chain of seeks
            /// while paused, so the next skip starts from the report. The
            /// fake MRP device does not change its position of 100 s.
            #[tokio::test]
            async fn swipe_direction_ends_paused_skip_chain() {
                use std::time::Duration;

                use ratv::SwipeDirection;
                use ratv::mrp::PlaybackState;

                let device = mrp::start_device().await;
                device.log.lock().unwrap().paused = true;
                let comp_log = companion::Fake::new(companion::Log {
                    paused: true,
                    ..companion::Log::default()
                });
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(
                    Some(comp_addr),
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                let mut np = tv.now_playing();
                let paused = np.wait_for(|n| n.state == Some(PlaybackState::Paused));
                tokio::time::timeout(mrp::WAIT_LIMIT, paused)
                    .await
                    .unwrap()
                    .unwrap();
                tv.skip(10.0).await.unwrap();
                tv.skip(10.0).await.unwrap();
                tv.swipe_direction(SwipeDirection::Left, 0.6, Duration::from_millis(16))
                    .await
                    .unwrap();
                tv.skip(10.0).await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&device.log, &comp_log).await;
                let seek = Command::SeekToPlaybackPosition;
                assert_sent(&device.log, &comp_log, &[seek, seek, seek], &[], &[]);
                assert_eq!(
                    comp_log.lock().unwrap().touches,
                    [(800, 500, 1), (200, 500, 2), (200, 500, 4)]
                );
                let log = device.log.lock().unwrap();
                assert_eq!(log.seeks, [110.0, 120.0, 110.0]);
                assert_eq!(log.buttons, []);
            }

            /// `play_apple_music_songs` goes to MRP. It changes the item,
            /// so it ends the chain of seeks while paused: the next skip
            /// starts from the report. The fake MRP device does not change
            /// its position of 100 s.
            #[tokio::test]
            async fn apple_music_songs_use_mrp_and_end_paused_skip_chain() {
                use ratv::mrp::{AppleMusicSongs, PlaybackState};

                fn assert_send<T: Send>(_: &T) {}

                let device = mrp::start_device().await;
                device.log.lock().unwrap().paused = true;
                let comp_log = companion::Fake::new(companion::Log {
                    paused: true,
                    ..companion::Log::default()
                });
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(
                    Some(comp_addr),
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                let mut np = tv.now_playing();
                let paused = np.wait_for(|n| n.state == Some(PlaybackState::Paused));
                tokio::time::timeout(mrp::WAIT_LIMIT, paused)
                    .await
                    .unwrap()
                    .unwrap();
                tv.skip(10.0).await.unwrap();
                tv.skip(10.0).await.unwrap();
                let mut songs = AppleMusicSongs::new(&[11, 12, 13]);
                songs.album = Some(10);
                songs.start = 1;
                // A host can run the call in a task of its own.
                let call = tv.play_apple_music_songs(&songs);
                assert_send(&call);
                call.await.unwrap();
                tv.skip(10.0).await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&device.log, &comp_log).await;
                let seek = Command::SeekToPlaybackPosition;
                let commands = [
                    seek,
                    seek,
                    Command::PrepareForSetQueue,
                    Command::SetPlaybackQueue,
                    Command::PlayItemInPlaybackQueue,
                    Command::Play,
                    seek,
                ];
                assert_sent(&device.log, &comp_log, &commands, &[], &[]);
                let log = device.log.lock().unwrap();
                assert_eq!(log.seeks, [110.0, 120.0, 110.0]);
                let expected = mrp::MusicQueue {
                    play: false,
                    album: Some(10),
                    songs: vec![11, 12, 13],
                };
                assert_eq!(mrp::music_queue(&log.command_messages[3]), expected);
                let moved = log.command_messages[4].options.as_ref().unwrap();
                assert_eq!(moved.playback_queue_offset, Some(1));
            }

            /// `play_apple_music_songs` needs MRP. On a handle with only
            /// Companion it fails, and Companion gets nothing. The song
            /// list is checked before the protocol.
            #[tokio::test]
            async fn apple_music_songs_without_mrp_fail() {
                use ratv::mrp::AppleMusicSongs;
                use ratv::{Argument, Error, Protocol};

                let comp_log = companion::Fake::default();
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(Some(comp_addr), None);
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                let one = AppleMusicSongs::new(&[11]);
                let err = tv.play_apple_music_songs(&one).await.unwrap_err();
                assert!(matches!(err, Error::NotConnected(Protocol::Mrp)), "{err}");
                let none = AppleMusicSongs::new(&[]);
                let err = tv.play_apple_music_songs(&none).await.unwrap_err();
                assert!(
                    matches!(err, Error::InvalidArgument(Argument::Songs)),
                    "{err}"
                );
                let mut late = AppleMusicSongs::new(&[11]);
                late.start = 1;
                let err = tv.play_apple_music_songs(&late).await.unwrap_err();
                assert!(
                    matches!(err, Error::InvalidArgument(Argument::StartIndex)),
                    "{err}"
                );
                tv.close().await.unwrap();
                comp_log.assert_closes(1).await;
                companion::assert_sent(&comp_log, &[], &[]);
            }

            /// A handle with only MRP.
            async fn connect_mrp_only() -> (mrp::Fake, AppleTv) {
                let device = mrp::start_device().await;
                let endpoints = Endpoints::new(
                    None,
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                (device.log, tv)
            }

            /// `toggle_captions` needs Companion. On a handle with only MRP
            /// it fails, and MRP gets nothing.
            #[tokio::test]
            async fn toggle_captions_without_companion_fails() {
                use ratv::{Error, Protocol};

                let (mrp_log, tv) = connect_mrp_only().await;
                let err = tv.toggle_captions().await.unwrap_err();
                assert!(
                    matches!(err, Error::NotConnected(Protocol::Companion)),
                    "{err}"
                );
                assert!(err.is_not_sent());
                tv.close().await.unwrap();
                mrp_log.assert_closes(3).await;
                let log = mrp_log.lock().unwrap();
                assert_eq!(log.buttons, []);
                assert_eq!(log.commands, []);
            }

            /// Both protocols, with a Companion device that reported
            /// captions off at connect.
            async fn connect_captions_off() -> (mrp::Fake, companion::Fake, AppleTv) {
                let device = mrp::start_device().await;
                let comp_log = companion::Fake::new(companion::Log {
                    now_playing_captions: Some(false),
                    ..companion::Log::default()
                });
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(
                    Some(comp_addr),
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                (device.log, comp_log, tv)
            }

            /// With both protocols open, `toggle_captions` goes over
            /// Companion and MRP gets no command. It reads the caption
            /// state of Companion: MRP and Companion report different
            /// titles, so the merged value has no caption state.
            #[tokio::test]
            async fn toggle_captions_reads_the_companion_state() {
                use companion::Value;

                let (mrp_log, comp_log, tv) = connect_captions_off().await;
                assert!(tv.wait_now_playing_known(mrp::WAIT_LIMIT).await);
                {
                    let merged = tv.now_playing();
                    let merged = merged.borrow();
                    assert_eq!(merged.title.as_deref(), Some("Song"));
                    assert_eq!(merged.captions_enabled, None);
                }
                let companion = tv.companion().unwrap().now_playing();
                assert_eq!(companion.borrow().title.as_deref(), Some("Nocturne"));
                assert_eq!(companion.borrow().captions_enabled, Some(false));
                tv.toggle_captions().await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[], &[]);
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
                let log = comp_log.lock().unwrap();
                let [content] = log.toggle_captions.as_slice() else {
                    panic!("{:?}", log.toggle_captions);
                };
                assert_eq!(
                    content.get("CaptionsEnabled"),
                    Some(&Value::Str("YES".into()))
                );
            }

            /// After Companion closed, `toggle_captions` fails with
            /// `Closed`, and MRP gets no command.
            #[tokio::test]
            async fn toggle_captions_after_companion_closed_does_not_use_mrp() {
                use ratv::{Error, Protocol};

                let (mrp_log, comp_log, tv) = connect_captions_off().await;
                tv.companion().unwrap().close().await.unwrap();
                assert!(tv.is_open(Protocol::Mrp));
                let err = tv.toggle_captions().await.unwrap_err();
                assert!(matches!(err, Error::Closed), "{err}");
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[], &[]);
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
                assert_eq!(comp_log.lock().unwrap().toggle_captions, []);
            }

            /// `tap` needs Companion. On a handle with only MRP it fails,
            /// and no Select key goes over MRP.
            #[tokio::test]
            async fn tap_without_companion_does_not_use_mrp() {
                use ratv::{Error, Protocol};

                let (mrp_log, tv) = connect_mrp_only().await;
                let err = tv.tap().await.unwrap_err();
                assert!(
                    matches!(err, Error::NotConnected(Protocol::Companion)),
                    "{err}"
                );
                tv.close().await.unwrap();
                mrp_log.assert_closes(3).await;
                let log = mrp_log.lock().unwrap();
                assert_eq!(log.buttons, []);
                assert_eq!(log.commands, []);
            }

            /// `swipe_direction` needs Companion for every distance, also
            /// for a distance that sends nothing.
            #[tokio::test]
            async fn swipe_direction_without_companion_fails() {
                use std::time::Duration;

                use ratv::{Error, Protocol, SwipeDirection};

                let (mrp_log, tv) = connect_mrp_only().await;
                for distance in [0.6, 0.0] {
                    let err = tv
                        .swipe_direction(SwipeDirection::Left, distance, Duration::from_millis(48))
                        .await
                        .unwrap_err();
                    assert!(
                        matches!(err, Error::NotConnected(Protocol::Companion)),
                        "{distance}: {err}"
                    );
                }
                tv.close().await.unwrap();
                mrp_log.assert_closes(3).await;
                let log = mrp_log.lock().unwrap();
                assert_eq!(log.buttons, []);
                assert_eq!(log.commands, []);
            }

            /// `text_field` and `delete_text` need Companion. On a handle
            /// with only MRP they fail, and nothing is sent.
            #[tokio::test]
            async fn text_field_and_delete_text_without_companion_fail() {
                use ratv::{Error, Protocol};

                let (mrp_log, tv) = connect_mrp_only().await;
                let err = tv.text_field().await.unwrap_err();
                assert!(
                    matches!(err, Error::NotConnected(Protocol::Companion)),
                    "{err}"
                );
                let err = tv.delete_text(1).await.unwrap_err();
                assert!(
                    matches!(err, Error::NotConnected(Protocol::Companion)),
                    "{err}"
                );
                tv.close().await.unwrap();
                mrp_log.assert_closes(3).await;
                let log = mrp_log.lock().unwrap();
                assert_eq!(log.buttons, []);
                assert_eq!(log.commands, []);
            }

            /// With both protocols open, `text_field` gives the focused
            /// text field of Companion, and `delete_text` sends one `_tiC`
            /// event with the count. MRP gets nothing.
            #[tokio::test]
            async fn text_field_and_delete_text_use_companion() {
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                let field = tv.text_field().await.unwrap().unwrap();
                assert_eq!(field.text_before, "hel");
                assert_eq!(field.text_after, "");
                assert_eq!(field.title.as_deref(), Some("Search"));
                assert_eq!(field.secure, Some(false));
                tv.delete_text(1).await.unwrap();
                let field = tv.text_field().await.unwrap().unwrap();
                assert_eq!(field.text_before, "he");
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[], &[]);
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
                let log = comp_log.lock().unwrap();
                assert_eq!(log.text_field.before, "he");
                let [operation] = log.text_operations.as_slice() else {
                    panic!("{:?}", log.text_operations);
                };
                assert_eq!(operation.delete, Some(1));
                assert_eq!(operation.insert, None);
            }

            /// With both protocols open, `click` goes over Companion as
            /// one `_hidC` message, and MRP gets no button event.
            #[tokio::test]
            async fn click_uses_companion() {
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.click(ratv::Key::Select).await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[(6, 0)], &[]);
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
            }

            /// `Key::TopMenu` has no Companion code, so its click is a press
            /// over MRP, and Companion gets no `_hidC` message.
            #[tokio::test]
            async fn click_of_mrp_only_key_uses_mrp() {
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.click(ratv::Key::TopMenu).await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[], &[]);
                assert_eq!(
                    mrp_log.lock().unwrap().buttons,
                    [(0x0c, 0x60, true), (0x0c, 0x60, false)]
                );
            }

            /// After Companion closed, `click` is a press over the open MRP.
            #[tokio::test]
            async fn click_uses_mrp_after_companion_closed() {
                use ratv::Protocol;

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.companion().unwrap().close().await.unwrap();
                assert!(!tv.is_open(Protocol::Companion));
                assert!(tv.is_open(Protocol::Mrp));
                tv.click(ratv::Key::Select).await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[], &[]);
                assert_eq!(
                    mrp_log.lock().unwrap().buttons,
                    [(1, 0x89, true), (1, 0x89, false)]
                );
            }

            /// After both protocols closed, `click` fails with `Closed`.
            #[tokio::test]
            async fn click_after_both_closed() {
                use ratv::{Error, Protocol};

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.close().await.unwrap();
                assert!(!tv.is_open(Protocol::Companion));
                assert!(!tv.is_open(Protocol::Mrp));
                let err = tv.click(ratv::Key::Select).await.unwrap_err();
                assert!(matches!(err, Error::Closed), "{err}");
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[], &[]);
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
            }

            /// `AppleTv::start_siri` fails with `SiriAsleep` when Companion
            /// reported that the device is asleep, and does not use MRP then.
            #[tokio::test]
            async fn siri_asleep_does_not_use_mrp() {
                use ratv::{Error, Siri};

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                let client = tv.companion().unwrap();
                client
                    .request(&companion::SendSystemStatus(1))
                    .await
                    .unwrap();
                let err = tv.start_siri().await.err().unwrap();
                assert!(matches!(err, Error::SiriAsleep), "{err}");
                // After the device reports awake, Siri starts over Companion.
                client
                    .request(&companion::SendSystemStatus(3))
                    .await
                    .unwrap();
                let siri = tv.start_siri().await.unwrap();
                assert!(matches!(siri, Siri::Companion(_)), "{siri:?}");
                drop(siri);
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_eq!(
                    comp_log.lock().unwrap().siri,
                    [
                        "click", "down", "up", "click", "down", "start", "up", "stop"
                    ]
                );
                // No Siri button over MRP.
                assert_eq!(mrp_log.lock().unwrap().buttons, []);
            }

            /// `key_down` presses over Companion, and its `KeyHold` releases
            /// over the same protocol. After Companion closed, the release
            /// fails and is not sent over MRP.
            #[tokio::test]
            async fn key_hold_releases_over_protocol_of_press() {
                use ratv::{Error, Key, KeyHold};

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                let hold = tv.key_down(Key::Select).await.unwrap();
                assert!(matches!(hold, KeyHold::Companion(_)), "{hold:?}");
                assert_eq!(comp_log.lock().unwrap().hid, [(6, 1)]);
                hold.release().await.unwrap();
                assert_eq!(comp_log.lock().unwrap().hid, [(6, 1), (6, 2)]);
                // No Companion key, so MRP.
                let hold = tv.key_down(Key::TopMenu).await.unwrap();
                assert!(matches!(hold, KeyHold::Mrp(_)), "{hold:?}");
                hold.release().await.unwrap();
                mrp_log.wait(|l| l.buttons.len() >= 2).await;
                let hold = tv.key_down(Key::Menu).await.unwrap();
                tv.companion().unwrap().close().await.unwrap();
                let err = hold.release().await.unwrap_err();
                assert!(matches!(err, Error::Closed), "{err}");
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_eq!(comp_log.lock().unwrap().hid, [(6, 1), (6, 2), (5, 1)]);
                // Only the TopMenu press and release.
                assert_eq!(
                    mrp_log.lock().unwrap().buttons,
                    [(0x0c, 0x60, true), (0x0c, 0x60, false)]
                );
            }

            /// In the screensaver, `play_pause` presses Menu, then waits for
            /// the command list on the merged now playing before it reads the
            /// state. Here the paused state and then the command list come
            /// only after the Menu answer, while the call runs, and the call
            /// resumes as `play` does. A call that reads the state right after
            /// Menu sees playing and sends only Menu.
            #[tokio::test]
            async fn play_pause_in_screensaver_waits_for_command_list() {
                use ratv::companion::{AttentionState, Event};
                use ratv::mrp::PlaybackState;

                let mut options = mrp::options();
                // Longer than the limit of the wait below, so that only the
                // command list ends the wait in time.
                options.state_wait = mrp::WAIT_LIMIT * 2;
                // No command list until the test pushes it.
                let (mrp_log, comp_log, tv) =
                    connect_with(|l| l.late_commands = true, &options).await;
                let client = tv.companion().unwrap();
                client
                    .request(&companion::SendSystemStatus(2))
                    .await
                    .unwrap();
                comp_log.lock().unwrap().menu_paused = true;
                assert_eq!(tv.last_power_state(), AttentionState::Screensaver);
                assert_eq!(
                    tv.now_playing().borrow().state,
                    Some(PlaybackState::Playing)
                );
                // After the answer to the Menu release, the fake sends an idle
                // event, then the paused state once `send_paused` is set. The
                // answer comes before the event, and `biased` polls
                // `play_pause` first, so a call that does not wait ends before
                // `send_paused` is set. The command list comes after the
                // merged state is paused.
                let mut events = client.events();
                let mut now_playing = tv.now_playing();
                let both = tokio::time::timeout(mrp::WAIT_LIMIT, async {
                    let release = async {
                        loop {
                            let event = events.recv().await.unwrap();
                            if event == Event::SystemStatus(AttentionState::Idle) {
                                break;
                            }
                        }
                        comp_log.lock().unwrap().send_paused = true;
                        now_playing
                            .wait_for(|n| n.state == Some(PlaybackState::Paused))
                            .await
                            .unwrap();
                        mrp_log.lock().unwrap().push_now = Some(mrp::commands_state());
                    };
                    tokio::join!(biased; tv.play_pause(), release)
                });
                let (result, ()) = both.await.unwrap();
                result.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                // The app lists neither Play nor TogglePlayPause, so `play`
                // presses the play/pause key.
                let hid = [(5, 1), (5, 2), (14, 1), (14, 2)];
                assert_sent(&mrp_log, &comp_log, &[], &hid, &[]);
            }

            /// `wait_for_state` waits until the merged now playing has the
            /// command list. Here the list comes only after the wait started.
            #[tokio::test]
            async fn wait_for_state_waits_for_command_list() {
                use ratv::mrp::Command;

                let mut options = mrp::options();
                // Longer than the limit of the wait below, so that only the
                // command list ends the wait in time.
                options.state_wait = mrp::WAIT_LIMIT * 2;
                let (mrp_log, comp_log, tv) =
                    connect_with(|l| l.late_commands = true, &options).await;
                assert_eq!(tv.now_playing().borrow().listed(Command::Pause), None);
                // `biased` polls the wait first, so it waits before the push.
                let push = async {
                    mrp_log.lock().unwrap().push_now = Some(mrp::commands_state());
                };
                let both = async { tokio::join!(biased; tv.wait_for_state(), push) };
                tokio::time::timeout(mrp::WAIT_LIMIT, both).await.unwrap();
                assert_eq!(tv.now_playing().borrow().listed(Command::Pause), Some(true));
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
            }

            /// `wait_for_state` ends after `state_wait` when the command list
            /// does not come.
            #[tokio::test]
            async fn wait_for_state_ends_after_state_wait() {
                use std::time::Duration;

                use ratv::mrp::Command;

                let mut options = mrp::options();
                options.state_wait = Duration::from_millis(200);
                // Before the connect, so that `state_wait` ends after this.
                let start = std::time::Instant::now();
                let (mrp_log, comp_log, tv) =
                    connect_with(|l| l.late_commands = true, &options).await;
                tokio::time::timeout(mrp::WAIT_LIMIT, tv.wait_for_state())
                    .await
                    .unwrap();
                assert!(start.elapsed() >= options.state_wait);
                assert_eq!(tv.now_playing().borrow().listed(Command::Pause), None);
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
            }

            /// After Companion closes, `play_pause` does not use the last
            /// Companion power state: it toggles over MRP. MRP alone has no
            /// power state.
            #[tokio::test]
            async fn play_pause_without_companion_toggles() {
                use ratv::Protocol;
                use ratv::companion::AttentionState;

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                let client = tv.companion().unwrap();
                client
                    .request(&companion::SendSystemStatus(2))
                    .await
                    .unwrap();
                assert_eq!(tv.last_power_state(), AttentionState::Screensaver);
                client.close().await.unwrap();
                assert!(!tv.is_open(Protocol::Companion));
                assert_eq!(tv.last_power_state(), AttentionState::Unknown);
                assert_eq!(client.last_power_state(), AttentionState::Screensaver);
                tv.play_pause().await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                // The app does not list `TogglePlayPause`, so the playing
                // item gets `Pause`.
                assert_sent(&mrp_log, &comp_log, &[Command::Pause], &[], &[]);
            }

            /// With `play_pause_key_when_nothing_plays`, `play_pause` presses
            /// the Companion key when MRP has no item, and sends no MRP
            /// command.
            #[tokio::test]
            async fn play_pause_presses_key_when_nothing_plays() {
                let mut options = mrp::options();
                options.play_pause_key_when_nothing_plays = true;
                let (mrp_log, comp_log, tv) = connect_with(|l| l.idle = true, &options).await;
                assert!(tv.wait_now_playing_known(mrp::WAIT_LIMIT).await);
                tv.play_pause().await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[(14, 1), (14, 2)], &[]);
                let log = mrp_log.lock().unwrap();
                assert!(log.buttons.is_empty(), "{:?}", log.buttons);
            }

            /// In the screensaver, `play_pause` only presses Menu, also
            /// with `play_pause_key_when_nothing_plays` and no item.
            #[tokio::test]
            async fn play_pause_key_rule_comes_after_screensaver() {
                let mut options = mrp::options();
                options.play_pause_key_when_nothing_plays = true;
                let (mrp_log, comp_log, tv) = connect_with(|l| l.idle = true, &options).await;
                assert!(tv.wait_now_playing_known(mrp::WAIT_LIMIT).await);
                tv.companion()
                    .unwrap()
                    .request(&companion::SendSystemStatus(2))
                    .await
                    .unwrap();
                tv.play_pause().await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[(5, 1), (5, 2)], &[]);
            }

            /// `connect_missing` keeps `play_pause_key_when_nothing_plays`
            /// of the old handle, not the value of its own options.
            #[tokio::test]
            async fn connect_missing_keeps_play_pause_key_rule() {
                let device = mrp::start_device().await;
                device.log.lock().unwrap().idle = true;
                let comp_log = companion::Fake::default();
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(
                    Some(comp_addr),
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let (credentials, off) = (mrp::credentials(), mrp::options());
                let mut on = mrp::options();
                on.play_pause_key_when_nothing_plays = true;
                let first = Endpoints::new(endpoints.companion, None);
                let tv = AppleTv::connect(&first, &credentials, &on).await.unwrap();
                let tv = tv
                    .connect_missing(&endpoints, &credentials, &off)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(tv.wait_now_playing_known(mrp::WAIT_LIMIT).await);
                tv.play_pause().await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&device.log, &comp_log).await;
                assert_sent(&device.log, &comp_log, &[], &[(14, 1), (14, 2)], &[]);
            }

            /// Without a command list, commands that MRP refuses with 404 go
            /// to Companion.
            #[tokio::test]
            async fn refused_commands_use_companion() {
                let refused = [
                    Command::Play,
                    Command::Pause,
                    Command::TogglePlayPause,
                    Command::BeginFastForward,
                    Command::EndFastForward,
                ];
                let (mrp_log, comp_log, tv) = connect(|l| {
                    // No command list. It would come only with commands that
                    // are not sent here.
                    l.late_commands = true;
                    l.not_supported = refused.map(|c| c as i32).to_vec();
                })
                .await;
                tv.play().await.unwrap();
                tv.pause().await.unwrap();
                tv.play_pause().await.unwrap();
                tv.begin_fast_forward().await.unwrap();
                tv.end_fast_forward().await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_eq!(mrp_log.lock().unwrap().commands, refused.map(|c| c as i32));
                let comp_log = comp_log.lock().unwrap();
                // Play, Pause, FastForwardBegin, FastForwardEnd, each as
                // `MediaControlCommand`: the connection uses the status form.
                assert_eq!(comp_log.media, [1, 2, 8, 9]);
                assert_eq!(comp_log.media_forms, [companion::MediaForm::Status; 4]);
                // The play/pause key: down and up.
                assert_eq!(comp_log.hid, [(14, 1), (14, 2)]);
            }

            /// A playback call that the command list of the app lacks goes
            /// to Companion in the media control form of the connection:
            /// `next` sends `MediaControlCommand` 3 in the status form, and
            /// no `_mcc`.
            #[tokio::test]
            async fn unlisted_command_uses_companion_status_form() {
                // The list of the fake MRP device lacks `NextTrack`.
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.next().await.unwrap();
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
                assert_sent(&mrp_log, &comp_log, &[], &[], &[3]);
                let comp_log = comp_log.lock().unwrap();
                assert_eq!(comp_log.media_forms, [companion::MediaForm::Status]);
                let sent = |id: &str| comp_log.seen.messages.iter().any(|m| m.id == id);
                assert!(sent("MediaControlCommand"));
                assert!(!sent("_mcc"));
            }

            /// `refresh` asks both protocols. With one protocol closed, it
            /// fails with `Closed` and still asks the other one, for each of
            /// the two.
            #[tokio::test]
            async fn refresh_asks_both() {
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                let requests = mrp_log.lock().unwrap().item_requests;
                let fetches = comp_log.lock().unwrap().now_playing_fetches;
                // The flags fetches of a connection in the status form.
                let flags_fetches = || comp_log.lock().unwrap().seen.media_fetches.len();
                assert_eq!(comp_log.lock().unwrap().interests, 9);
                assert_eq!(flags_fetches(), 1);
                tv.refresh().await.unwrap();
                assert_eq!(comp_log.lock().unwrap().interests, 9);
                assert_eq!(flags_fetches(), 2);
                assert_eq!(comp_log.lock().unwrap().now_playing_fetches, fetches + 1);
                assert_eq!(mrp_log.lock().unwrap().item_requests, requests + 1);
                tv.companion().unwrap().close().await.unwrap();
                let err = tv.refresh().await.unwrap_err();
                assert!(matches!(err, ratv::Error::Closed), "{err}");
                assert_eq!(mrp_log.lock().unwrap().item_requests, requests + 2);
                // With the seven `_interest` events of the close.
                assert_eq!(comp_log.lock().unwrap().interests, 16);
                assert_eq!(flags_fetches(), 2);
                assert_eq!(comp_log.lock().unwrap().now_playing_fetches, fetches + 1);
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;

                // The same with MRP closed.
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                let requests = mrp_log.lock().unwrap().item_requests;
                let fetches = comp_log.lock().unwrap().now_playing_fetches;
                assert_eq!(comp_log.lock().unwrap().interests, 9);
                tv.mrp().unwrap().close().await.unwrap();
                let err = tv.refresh().await.unwrap_err();
                assert!(matches!(err, ratv::Error::Closed), "{err}");
                assert_eq!(comp_log.lock().unwrap().interests, 9);
                assert_eq!(comp_log.lock().unwrap().seen.media_fetches.len(), 2);
                assert_eq!(comp_log.lock().unwrap().now_playing_fetches, fetches + 1);
                assert_eq!(mrp_log.lock().unwrap().item_requests, requests);
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
            }

            /// When both protocols fail, `refresh` returns the Companion
            /// error.
            #[tokio::test]
            async fn refresh_returns_companion_error_first() {
                let mut options = mrp::options();
                options.connect_timeout = Some(mrp::WAIT_LIMIT);
                // Short, so the fetch without an answer ends soon.
                options.timeout = std::time::Duration::from_millis(300);
                let (mrp_log, comp_log, tv) = connect_with(|_| {}, &options).await;
                let fetches = comp_log.lock().unwrap().now_playing_fetches;
                comp_log.lock().unwrap().no_now_playing = true;
                tv.mrp().unwrap().close().await.unwrap();
                let err = tv.refresh().await.unwrap_err();
                assert!(matches!(err, ratv::Error::NoAnswer(_)), "{err}");
                assert_eq!(comp_log.lock().unwrap().now_playing_fetches, fetches + 1);
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
            }

            /// Companion connects first and MRP joins with a paused item
            /// that only MRP knows. The merged value of the new handle is
            /// known only when it holds the item.
            #[tokio::test]
            async fn joined_mrp_is_known_with_its_first_value() {
                let device = mrp::start_device().await;
                device.log.lock().unwrap().no_item = mrp::NoItem::State;
                let comp_log = companion::Fake::default();
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(
                    Some(comp_addr),
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let (credentials, options) = (mrp::credentials(), mrp::options());
                let first = Endpoints::new(endpoints.companion, None);
                let tv = AppleTv::connect(&first, &credentials, &options)
                    .await
                    .unwrap();
                let tv = tv
                    .connect_missing(&endpoints, &credentials, &options)
                    .await
                    .unwrap()
                    .unwrap();
                let np = tv.now_playing();
                // Read in this order: the flag is set after the value.
                let known = tv.now_playing_known();
                assert!(!known || np.borrow().duration.is_some());
                assert!(tv.wait_now_playing_known(mrp::WAIT_LIMIT).await);
                assert!(np.borrow().duration.is_some());
                tv.close().await.unwrap();
                assert_graceful(&device.log, &comp_log).await;
            }

            /// With both protocols, now playing is known and empty when
            /// nothing plays.
            #[tokio::test]
            async fn both_are_known_when_nothing_plays() {
                let (mrp_log, comp_log, tv) = connect(|l| l.idle = true).await;
                assert!(tv.wait_now_playing_known(mrp::WAIT_LIMIT).await);
                assert_eq!(*tv.now_playing().borrow(), ratv::mrp::NowPlaying::default());
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;
            }

            /// Over MRP alone, now playing is known when nothing plays.
            #[tokio::test]
            async fn mrp_alone_is_known_when_nothing_plays() {
                let device = mrp::start_device().await;
                device.log.lock().unwrap().idle = true;
                let endpoints = Endpoints::new(
                    None,
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                assert!(tv.wait_now_playing_known(mrp::WAIT_LIMIT).await);
                assert_eq!(*tv.now_playing().borrow(), ratv::mrp::NowPlaying::default());
                tv.close().await.unwrap();
                device.log.assert_closes(3).await;
            }

            /// `close` and a drop of the last clone end the sessions and
            /// close all connections gracefully.
            #[tokio::test]
            async fn close_and_drop_are_graceful() {
                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                tv.close().await.unwrap();
                assert_graceful(&mrp_log, &comp_log).await;

                let (mrp_log, comp_log, tv) = connect(|_| {}).await;
                drop(tv);
                assert_graceful(&mrp_log, &comp_log).await;
            }

            /// A device that asks for the AirPlay password leaves the handle
            /// with Companion only. `connect_missing` with the password in
            /// the options connects MRP.
            #[tokio::test]
            async fn airplay_password_connects_mrp_later() {
                use ratv::{Error, Protocol, SecretString};

                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let mrp_addr = listener.local_addr().unwrap();
                let (first, second) = (mrp::Fake::default(), mrp::Fake::default());
                for log in [&first, &second] {
                    let mut log = log.lock().unwrap();
                    log.challenge = Some(mrp::CHALLENGE);
                    log.password = Some("secret");
                }
                let devices = vec![
                    (first.clone(), mrp::Fault::None),
                    (second.clone(), mrp::Fault::None),
                ];
                mrp::spawn_fake(&first, mrp::serve(listener, devices));
                let comp_log = companion::Fake::default();
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(Some(comp_addr), Some(mrp_addr));
                let (credentials, mut options) = (mrp::credentials(), mrp::options());

                let tv = AppleTv::connect(&endpoints, &credentials, &options)
                    .await
                    .unwrap();
                assert!(tv.is_open(Protocol::Companion));
                assert!(!tv.is_open(Protocol::Mrp));
                assert!(tv.connect_error(Protocol::Companion).is_none());
                let err = tv.connect_error(Protocol::Mrp).unwrap();
                assert!(
                    matches!(*err, Error::Airplay(ratv_airplay::Error::PasswordRequired)),
                    "{err:?}"
                );
                assert!(err.is_password_required());
                // Control. The events connection was not made.
                first.assert_closes(1).await;
                assert!(first.lock().unwrap().teardown);

                options.airplay_password = Some(SecretString::from("secret"));
                let tv = tv
                    .connect_missing(&endpoints, &credentials, &options)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(tv.is_open(Protocol::Companion));
                assert!(tv.is_open(Protocol::Mrp));
                assert!(tv.connect_error(Protocol::Mrp).is_none());
                {
                    let log = second.lock().unwrap();
                    assert_eq!(log.requests[0].authorization, None);
                    assert!(log.requests[1].authorization.is_some());
                    assert!(log.requests[1..].iter().all(|r| !r.refused));
                }
                tv.close().await.unwrap();
                assert_graceful(&second, &comp_log).await;
            }

            /// `ratv::pair` with only an AirPlay address pairs with the
            /// AirPlay password of a device that shows no PIN.
            #[tokio::test]
            async fn pairing_with_password() {
                use ratv::{PairOptions, SecretString};

                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let endpoints = Endpoints::new(None, Some(listener.local_addr().unwrap()));
                let device = tokio::spawn(mrp::pair_device_with(listener, "hunter2-airplay"));
                let creds = ratv::pair(&endpoints, &PairOptions::default())
                    .await
                    .unwrap()
                    .finish_with_password(&SecretString::from("hunter2-airplay"))
                    .await
                    .unwrap();
                assert_eq!(creds.accessory_id(), mrp::DEVICE_ID);
                let (controller, _) = tokio::time::timeout(mrp::WAIT_LIMIT, device)
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(creds.client_id(), controller.unwrap().id);
            }

            /// When the device has locked the password check, the handle is
            /// connected with Companion only, and the MRP error says so.
            #[tokio::test]
            async fn airplay_password_locked_keeps_companion() {
                use ratv::{Error, Protocol, SecretString};

                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let mrp_addr = listener.local_addr().unwrap();
                let mrp_log = mrp::Fake::default();
                {
                    let mut log = mrp_log.lock().unwrap();
                    log.challenge = Some(mrp::CHALLENGE);
                    log.password = Some("secret");
                }
                let devices = vec![(mrp_log.clone(), mrp::Fault::PasswordLocked)];
                mrp::spawn_fake(&mrp_log, mrp::serve(listener, devices));
                let comp_log = companion::Fake::default();
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(Some(comp_addr), Some(mrp_addr));
                let mut options = mrp::options();
                options.airplay_password = Some(SecretString::from("secret"));

                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &options)
                    .await
                    .unwrap();
                assert!(tv.is_open(Protocol::Companion));
                assert!(!tv.is_open(Protocol::Mrp));
                let err = tv.connect_error(Protocol::Mrp).unwrap();
                assert!(
                    matches!(*err, Error::Airplay(ratv_airplay::Error::PasswordLocked)),
                    "{err:?}"
                );
                assert!(err.is_password_locked());
                // Control. The events connection was not made.
                mrp_log.assert_closes(1).await;
                tv.close().await.unwrap();
                comp_log.assert_closes(1).await;
            }

            /// When the device allows access only to people who share its
            /// home, it answers pair-verify M1 with an empty body. The handle
            /// is connected with Companion only, and the MRP error says so.
            #[tokio::test]
            async fn airplay_access_denied_keeps_companion() {
                use ratv::{Error, Protocol};

                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let mrp_addr = listener.local_addr().unwrap();
                let mrp_log = mrp::Fake::default();
                let devices = vec![(mrp_log.clone(), mrp::Fault::VerifyEmpty)];
                mrp::spawn_fake(&mrp_log, mrp::serve(listener, devices));
                let comp_log = companion::Fake::default();
                let comp_addr = listen(mrp::controller(), comp_log.clone()).await;
                let endpoints = Endpoints::new(Some(comp_addr), Some(mrp_addr));

                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                assert!(tv.is_open(Protocol::Companion));
                assert!(!tv.is_open(Protocol::Mrp));
                let err = tv.connect_error(Protocol::Mrp).unwrap();
                assert!(
                    matches!(*err, Error::Airplay(ratv_airplay::Error::AccessDenied)),
                    "{err:?}"
                );
                assert!(err.is_access_denied());
                assert!(err.is_rejected());
                // Control. The events connection was not made.
                mrp_log.assert_closes(1).await;
                tv.close().await.unwrap();
                comp_log.assert_closes(1).await;
            }

            /// `ratv::pair` with only an AirPlay address fails with the
            /// access denied error when the device answers the pairing start
            /// with status 403.
            #[tokio::test]
            async fn pairing_start_access_denied() {
                use ratv::{Error, PairOptions};

                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let endpoints = Endpoints::new(None, Some(listener.local_addr().unwrap()));
                let device = tokio::spawn(mrp::pair_device_refusing(listener, 1, 403));
                let err = ratv::pair(&endpoints, &PairOptions::default())
                    .await
                    .unwrap_err();
                assert!(
                    matches!(err, Error::Airplay(ratv_airplay::Error::AccessDenied)),
                    "{err:?}"
                );
                assert!(err.is_access_denied());
                let uris = tokio::time::timeout(mrp::WAIT_LIMIT, device)
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(uris, ["/pair-pin-start", "/pair-setup"]);
            }

            /// Waits until the client has ended both sessions and closed all
            /// connections gracefully. Use it in each test that closes or
            /// drops an `AppleTv`.
            async fn assert_graceful(mrp_log: &mrp::Fake, comp_log: &companion::Fake) {
                mrp_log.assert_closes(3).await;
                comp_log.assert_closes(1).await;
                assert!(mrp_log.lock().unwrap().teardown);
                assert!(comp_log.lock().unwrap().session_stopped);
            }
        }
    }
}
