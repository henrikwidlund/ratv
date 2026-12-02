//! End-to-end tests of `AppleTv` against a fake MRP device and a fake
//! Companion device at the same time.

// Each fake is in its own module, so equal names do not clash. The tests are
// in a child module, which can use the private items of both.
#[allow(dead_code, unused_imports)]
mod mrp_device {
    include!("support/mrp_device.rs");

    mod companion_device {
        include!("support/companion_device.rs");

        mod tests {
            use std::sync::Arc;

            use ed25519_dalek::SigningKey;
            use ratv::mrp::Command;
            use ratv::{AppleTv, Endpoints};
            use ratv_hap::accessory::PairedController;

            use super::super as mrp;
            use super::{self as companion, listen};

            type MrpLog = mrp::Watched<mrp::Log>;
            type CompanionLog = companion::Watched<companion::Log>;

            /// MRP and Companion devices that accept the same credentials.
            async fn connect(
                configure: impl FnOnce(&mut mrp::Log),
            ) -> (Arc<MrpLog>, Arc<CompanionLog>, AppleTv) {
                let device = mrp::start_device().await;
                configure(&mut device.log.lock().unwrap());
                let controller = PairedController {
                    id: mrp::CLIENT_ID.to_vec(),
                    ltpk: SigningKey::from_bytes(&mrp::CLIENT_SEED)
                        .verifying_key()
                        .to_bytes(),
                    metadata: None,
                };
                let comp_log = Arc::<CompanionLog>::default();
                let comp_addr = listen(controller, comp_log.clone()).await;
                let endpoints = Endpoints {
                    companion: Some(comp_addr),
                    airplay: Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                };
                let tv = AppleTv::connect(&endpoints, &mrp::credentials(), &mrp::options())
                    .await
                    .unwrap();
                (device.log, comp_log, tv)
            }

            /// `AppleTv::connect`, `connect_missing` and `pair` with a time
            /// limit of zero fail before they connect, also when all
            /// protocols are open.
            #[tokio::test]
            async fn zero_time_limits_are_refused() {
                use std::time::Duration;

                use ratv::{Argument, ClientOptions, Error, PairOptions};

                type Change = fn(&mut ClientOptions);

                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = listener.local_addr().unwrap();
                let endpoints = Endpoints {
                    companion: Some(addr),
                    airplay: Some(addr),
                };
                let (_, _, tv) = connect(|_| {}).await;
                let credentials = mrp::credentials();
                let cases: [(Change, Argument); 3] = [
                    (|o| o.timeout = Duration::ZERO, Argument::Timeout),
                    (
                        |o| o.connect_timeout = Some(Duration::ZERO),
                        Argument::ConnectTimeout,
                    ),
                    (
                        |o| o.stall_timeout = Some(Duration::ZERO),
                        Argument::StallTimeout,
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
                // A wait for a connect that must not come. A connect made by
                // the calls above is done before they return, so a short
                // wait finds it.
                let accepted =
                    tokio::time::timeout(Duration::from_millis(50), listener.accept()).await;
                assert!(accepted.is_err(), "connected");
                // Valid options with all protocols open give `None`.
                let options = mrp::options();
                let none = tv.connect_missing(&endpoints, &credentials, &options).await;
                assert!(none.unwrap().is_none());
                tv.close().await.unwrap();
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

                let (_mrp_log, _comp_log, tv) = connect(|_| {}).await;
                tv.mrp().unwrap().close().await.unwrap();
                assert!(tv.closed().await.is_none());
                // A wait for an end that must not come. The closed MRP would
                // end it at once, so a short wait finds it.
                let waited =
                    tokio::time::timeout(Duration::from_millis(100), tv.closed_protocol()).await;
                assert!(waited.is_err());
                let close = async {
                    tv.companion().unwrap().close().await.unwrap();
                };
                // `biased` polls `closed_protocol` first, so it waits before
                // the close starts.
                let (closed, ()) = tokio::join!(biased; tv.closed_protocol(), close);
                let (protocol, reason) = closed.unwrap();
                assert_eq!(protocol, Protocol::Companion);
                assert!(reason.is_none(), "{reason:?}");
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
                assert_eq!(mrp_log.lock().unwrap().commands, refused.map(|c| c as i32));
                let comp_log = comp_log.lock().unwrap();
                // Play, Pause, FastForwardBegin, FastForwardEnd.
                assert_eq!(comp_log.media, [1, 2, 8, 9]);
                // The play/pause key: down and up.
                assert_eq!(comp_log.hid, [(14, 1), (14, 2)]);
            }
        }
    }
}
