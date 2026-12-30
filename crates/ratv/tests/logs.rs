//! Checks that logs are in the `session` span of their connection, pairing or
//! `AppleTv` connect, and that they do not hold the PIN or the credentials.
//! Also checks that they hold personal data only with the feature
//! `sensitive-logs`. CI runs this file with and without the feature.
//!
//! One test in its own binary: no other test thread can register a log
//! callsite while the capture starts, which could turn it off.

#![allow(
    clippy::unwrap_used,
    clippy::disallowed_methods,
    reason = "fake devices may panic and write without a time limit"
)]

// Each fake is in its own module, so equal names do not clash. The test is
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
            use std::sync::{Arc, Mutex};

            use ratv::companion::{self, HidCommand, SiriOptions};
            use ratv::mrp::{self, Button};
            use ratv::{AppleTv, Credentials, Endpoints, ExposeSecret};
            use tokio::net::TcpListener;

            use super as companion_fake;
            use super::super as mrp_fake;

            include!("support/logs.rs");

            /// Panics if the logs hold the PIN of the fake devices, or the
            /// text or the secret key of one of `credentials`. Also with the
            /// feature `sensitive-logs`: it logs received messages, which
            /// never hold these.
            fn assert_no_secrets(logs: &LogBuffer, credentials: &[&Credentials]) {
                let text = logs.text();
                for pin in [companion_fake::PIN, mrp_fake::PIN] {
                    assert!(!pin_in_text(&text, pin), "PIN in logs:\n{text}");
                    let bytes = format!("{:?}", pin.as_bytes());
                    // Without the brackets, so it is also found inside a longer list.
                    let bytes = &bytes[1..bytes.len() - 1];
                    assert!(!in_byte_list(&text, bytes), "PIN in logs:\n{text}");
                }
                for credentials in credentials {
                    let secret = credentials.to_secret_string();
                    let secret = secret.expose_secret();
                    let key = secret.split(':').nth(1).expect("secret key");
                    let bytes: Vec<u8> = (0..key.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&key[i..i + 2], 16).unwrap())
                        .collect();
                    // The inside of the key as a byte string `b"..."`.
                    let escaped = format!("{:?}", bytes::Bytes::copy_from_slice(&bytes));
                    let escaped = &escaped[2..escaped.len() - 1];
                    // The key as text, in hex, as a byte string and as a list
                    // of bytes.
                    for form in [
                        escaped.to_owned(),
                        secret.to_owned(),
                        key.to_owned(),
                        key.to_uppercase(),
                        format!("{bytes:x?}"),
                        format!("{bytes:X?}"),
                        format!("{bytes:02x?}"),
                        format!("{bytes:02X?}"),
                    ] {
                        assert!(!text.contains(&form), "secret in logs:\n{text}");
                    }
                    let list = format!("{bytes:?}");
                    // Without the brackets, so it is also found inside a longer list.
                    let list = &list[1..list.len() - 1];
                    assert!(!in_byte_list(&text, list), "secret in logs:\n{text}");
                }
            }

            /// Panics unless each of `data` is in the logs if `shown`, and
            /// not in the logs if not `shown`. Checks the text as whole
            /// words, and its bytes as a list of numbers, as binary data is
            /// logged.
            fn assert_in_logs(logs: &LogBuffer, data: &[&str], shown: bool) {
                let text = logs.text();
                for item in data {
                    let bytes = format!("{:?}", item.as_bytes());
                    // Without the brackets, so it is also found inside a longer list.
                    let bytes = &bytes[1..bytes.len() - 1];
                    let found = in_words(&text, item) || in_byte_list(&text, bytes);
                    assert_eq!(found, shown, "{item:?} in logs: {found}\n{text}");
                }
            }

            /// True if `text` has `item` as whole words: the chars before
            /// and after it are not letters or digits, so "Ben" is not
            /// found in "Bench". In a byte string, as `b"KStray frame"`, the
            /// bytes next to it can be letters, so there each match counts.
            fn in_words(text: &str, item: &str) -> bool {
                text.match_indices(item).any(|(i, _)| {
                    let (head, tail) = (&text[..i], &text[i + item.len()..]);
                    let before = head.chars().next_back();
                    let after = tail.chars().next();
                    let whole = !before.is_some_and(char::is_alphanumeric)
                        && !after.is_some_and(char::is_alphanumeric);
                    whole || in_byte_string(head, tail)
                })
            }

            /// True if `head` ends inside a byte string `b"..."` that `tail`
            /// closes on the same line. A byte string starts at a `b"` with
            /// no letter or digit before the `b`. Each start is checked on
            /// its own, so a raw `"` earlier on the line, as in a Display
            /// field, does not matter.
            fn in_byte_string(head: &str, tail: &str) -> bool {
                let line = &head[head.rfind('\n').map_or(0, |n| n + 1)..];
                let open = line.match_indices("b\"").any(|(i, _)| {
                    !line[..i]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_alphanumeric)
                        && !has_close(&line[i + 2..])
                });
                open && tail.lines().next().is_some_and(has_close)
            }

            /// True if `text` has a `"` that is not escaped. Skips escaped
            /// chars such as `\"`, which can be in the bytes.
            fn has_close(text: &str) -> bool {
                let mut chars = text.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            chars.next();
                        }
                        '"' => return true,
                        _ => {}
                    }
                }
                false
            }

            /// Checks `in_words` with escaped and raw quotes, and with text
            /// that is not in a byte string.
            fn check_in_words() {
                // An escaped quote in the bytes before the item.
                assert!(in_words(
                    r#"payload: Some((9, b"Ac\"3\x04Song\x12"))"#,
                    "Song"
                ));
                // A raw quote earlier on the line.
                assert!(in_words(r#"err=a"b payload=b"\x04Song\x12""#, "Song"));
                // Both.
                assert!(in_words(r#"err=a"b payload=b"Ac\"3\x04Song\x12""#, "Song"));
                // Next to a letter outside a byte string.
                assert!(!in_words(r#"name="xSong""#, "Song"));
                // A word that ends in `b` before a quote is not a byte string.
                assert!(!in_words(r#"verb"xSong""#, "Song"));
                // A byte string that closes before the item.
                assert!(!in_words(r#"p=b"ab" name="xSong""#, "Song"));
                // A byte string after one that is closed.
                assert!(in_words(r#"p=b"ab" q=b"\x04Song""#, "Song"));
                // An escaped `\` before the close.
                assert!(!in_words(r#"p=b"a\\" name="xSong""#, "Song"));
                // A tail with only an escaped quote does not close the string.
                assert!(!in_words(r#"p=b"\x04Song\"x"#, "Song"));
                // Only the line of the item counts.
                assert!(in_words("x\nb\"\\x04Song\"", "Song"));
                assert!(!in_words("p=b\"\\x04Song\nx\"", "Song"));
                assert!(!in_words("p=b\"\\x04\nxSong\"", "Song"));
            }

            /// True if `text` has `pin` as text. Outside byte strings, whole
            /// words only, so `pin=0428` and `"0428"` are found, but not a
            /// number such as `10428` or `0.0428`. In a byte string
            /// `b"..."`, the chars next to it can be letters or digits, as in
            /// `b"\x040428"`. A match that starts inside an escape does not
            /// count.
            fn pin_in_text(text: &str, pin: &str) -> bool {
                text.match_indices(pin).any(|(i, _)| {
                    let (head, tail) = (&text[..i], &text[i + pin.len()..]);
                    let before = head
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '.');
                    let after = tail
                        .trim_start_matches('.')
                        .chars()
                        .next()
                        .is_some_and(char::is_alphanumeric);
                    !in_escape(head) && ((!before && !after) || in_byte_string(head, tail))
                })
            }

            /// True if `head` ends inside an escape such as `\0` or `\x10`,
            /// so the next char is not a byte of its own.
            fn in_escape(head: &str) -> bool {
                let odd = |s: &str| (s.len() - s.trim_end_matches('\\').len()) % 2 == 1;
                let rest = head
                    .strip_suffix(|c: char| c.is_ascii_hexdigit())
                    .unwrap_or(head);
                odd(head) || rest.strip_suffix('x').is_some_and(odd)
            }

            /// Checks `pin_in_text` in and outside byte strings.
            fn check_pin_in_text() {
                assert!(pin_in_text("pin=0428", "0428"));
                assert!(!pin_in_text("n=10428 f=0.0428", "0428"));
                // A dot after it, but not a decimal number.
                assert!(pin_in_text("v=0428.", "0428"));
                assert!(!pin_in_text("v=0428.5", "0428"));
                // After a hex escape in a byte string.
                assert!(pin_in_text(r#"p=b"\x040428""#, "0428"));
                // Part of an escape: `\0` or `\x10` and then "428".
                assert!(!pin_in_text(r#"p=b"\0428""#, "0428"));
                assert!(!pin_in_text(r#"p=b"\x10428""#, "0428"));
                // Part of `\x04`.
                assert!(!pin_in_text(r#"p=b"\x0428""#, "0428"));
                // After an escaped `\`, also with "x1" after it.
                assert!(pin_in_text(r#"p=b"\\0428""#, "0428"));
                assert!(pin_in_text(r#"p=b"\\x10428""#, "0428"));
            }

            /// True if `text` has `bytes` (numbers split by ", ") as whole
            /// numbers in a byte list, so "66, 101" is not found in "166, 101".
            fn in_byte_list(text: &str, bytes: &str) -> bool {
                text.match_indices(bytes).any(|(i, _)| {
                    let before = text[..i].ends_with(['[', ' ']);
                    let after = text[i + bytes.len()..].starts_with([']', ',']);
                    before && after
                })
            }

            #[tokio::test]
            async fn logs_are_in_session_span_and_show_personal_data_only_with_feature() {
                check_in_words();
                check_pin_in_text();
                companion_logs().await;
                media_control_logs().await;
                mrp_logs().await;
                apple_tv_logs().await;
                warn_keeps_span_at_info().await;
                personal_data_logs().await;
                airplay_password_logs().await;
                pairing_password_logs().await;
            }

            /// Each password challenge gives one `password challenge` line,
            /// with and without a password set. The password, its hash and
            /// the `Authorization` values are not in the logs, and `Debug`
            /// of the options does not show the password.
            async fn airplay_password_logs() {
                use ratv::SecretString;

                const PASSWORD: &str = "0pen-Sesame-42";
                let challenge_lines = |logs: &LogBuffer| {
                    let text = logs.text();
                    text.lines()
                        .filter(|line| line.ends_with("password challenge"))
                        .count()
                };
                let start = async || {
                    let device = mrp_fake::start_device().await;
                    {
                        let mut log = device.log.lock().unwrap();
                        log.challenge = Some(mrp_fake::CHALLENGE);
                        log.password = Some(PASSWORD);
                    }
                    let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
                    (device, addr)
                };
                let creds = mrp_fake::credentials();

                let (logs, guard) = LogBuffer::capture();
                let (device, addr) = start().await;
                let mut options = mrp_fake::options();
                options.airplay_password = Some(SecretString::from(PASSWORD));
                let client = mrp::Client::connect(addr, &creds, &options).await.unwrap();
                // A feedback request with the answer is sent and logged.
                device.log.wait(|l| l.feedback >= 1).await;
                client.close().await.unwrap();
                device.log.assert_closes(3).await;
                assert_eq!(challenge_lines(&logs), 1, "{}", logs.text());
                let span = logs.span_of("password challenge");
                assert!(span.contains("protocol=\"mrp\""), "{span}");
                assert_no_secrets(&logs, &[&creds]);

                let mut hidden = vec![PASSWORD.to_owned(), mrp_fake::password_hash(PASSWORD)];
                let values: Vec<String> = {
                    let log = device.log.lock().unwrap();
                    log.requests
                        .iter()
                        .filter_map(|r| r.authorization.clone())
                        .collect()
                };
                // The first SETUP again, RECORD, the data stream SETUP,
                // feedback and TEARDOWN.
                assert!(values.len() >= 5, "{values:?}");
                for value in values {
                    let response = value.rsplit('"').nth(1).unwrap();
                    assert_eq!(response.len(), 32, "{value}");
                    hidden.push(response.to_owned());
                    hidden.push(value);
                }
                let text = format!("{}\n{options:?}\n{:?}", logs.text(), options.clone());
                for value in &hidden {
                    assert!(!text.contains(&value[..]), "{value} in:\n{text}");
                }
                assert!(format!("{options:?}").contains("airplay_password: Some("));
                drop(guard);

                // Without a password, the challenge is logged too.
                let (logs, _guard) = LogBuffer::capture_with("ratv=debug");
                let (device, addr) = start().await;
                let err = mrp::Client::connect(addr, &creds, &mrp_fake::options())
                    .await
                    .unwrap_err();
                assert!(err.is_password_required(), "{err:?}");
                // Control. The events connection was not made.
                device.log.assert_closes(1).await;
                assert_eq!(challenge_lines(&logs), 1, "{}", logs.text());
                assert!(!logs.text().contains(PASSWORD));
            }

            /// A pairing with the AirPlay password logs `password accepted`
            /// and never the password, over Companion and over AirPlay.
            async fn pairing_password_logs() {
                use std::fmt::Write;

                use ratv::SecretString;

                const PASSWORD: &str = "0pen-Sesame-42";
                let (logs, _guard) = LogBuffer::capture();
                let (client, device) = tokio::io::duplex(8192);
                let device = tokio::spawn(companion_fake::device_pair_setup_with_password(
                    device, PASSWORD,
                ));
                let first = companion::pair_stream(client, &companion::PairOptions::default())
                    .await
                    .unwrap()
                    .finish_with_password(&SecretString::from(PASSWORD))
                    .await
                    .unwrap();
                tokio::time::timeout(companion_fake::WAIT_LIMIT, device)
                    .await
                    .unwrap()
                    .unwrap();

                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let addr = listener.local_addr().unwrap();
                let pair_log = mrp_fake::Fake::default();
                mrp_fake::spawn_fake(&pair_log, mrp_fake::pair_device_with(listener, PASSWORD));
                let second = mrp::pair(addr, &mrp::PairOptions::default())
                    .await
                    .unwrap()
                    .finish_with_password(&SecretString::from(PASSWORD))
                    .await
                    .unwrap();

                assert_no_secrets(&logs, &[&first, &second]);
                let text = logs.text();
                let accepted = text
                    .lines()
                    .filter(|line| line.ends_with("password accepted"))
                    .count();
                assert_eq!(accepted, 2, "{text}");
                assert!(!text.contains("PIN accepted"), "{text}");
                let bytes = format!("{:?}", PASSWORD.as_bytes());
                let hex = PASSWORD.bytes().fold(String::new(), |mut hex, b| {
                    write!(hex, "{b:02x}").unwrap();
                    hex
                });
                for hidden in [PASSWORD, &bytes[1..bytes.len() - 1], &hex] {
                    assert!(!text.contains(hidden), "{hidden} in:\n{text}");
                }
            }

            /// Makes the fake device send three text events: a `_tiC` that
            /// the client reads, a `_tiStarted` whose `_tiD` is not a plist
            /// and a `_tiC` with another version.
            async fn device_text_events(client: &companion::Client, log: &companion_fake::Fake) {
                let typed = companion_fake::DeviceText {
                    before: "Typed words".into(),
                    title: "Field title".into(),
                    ..Default::default()
                };
                let typed = companion_fake::DevicePayload::of(&typed);
                let other = companion_fake::DeviceText {
                    before: "Other version".into(),
                    ..Default::default()
                };
                let other = companion_fake::DevicePayload {
                    version: Some(2),
                    ..companion_fake::DevicePayload::of(&other)
                };
                let no_plist = companion_fake::DevicePayload {
                    data: companion_fake::PayloadData::NotPlist,
                    ..typed.clone()
                };
                let event = |id, payload| companion_fake::TextEvent { id, payload };
                log.lock().unwrap().text_events = vec![
                    event("_tiC", typed),
                    event("_tiStarted", no_plist),
                    event("_tiC", other),
                ];
                log.wait(|l| l.text_events.is_empty()).await;
                // Its answer comes after the events.
                client.accounts().await.unwrap();
                assert_eq!(log.lock().unwrap().sent_text_events.len(), 3);
            }

            /// Titles, account names, text input, data that the client cannot
            /// read and messages sent during Siri are in the logs only with
            /// the feature `sensitive-logs`. Without the feature, the device
            /// name is not in the logs either.
            async fn personal_data_logs() {
                let (logs, _guard) = LogBuffer::capture();
                let (creds, controller) = companion_fake::pair().await;
                let log = companion_fake::Fake::default();
                let addr = companion_fake::listen(controller, log.clone()).await;
                let client = companion::Client::connect(addr, &creds, &companion_fake::options())
                    .await
                    .unwrap();
                assert_eq!(
                    client.now_playing().borrow().title.as_deref(),
                    Some("Nocturne")
                );
                let accounts = client.accounts().await.unwrap();
                assert_eq!(accounts[0].name, "Anna");
                client.set_text("Quiet words").await.unwrap();
                assert_eq!(client.text().await.unwrap().as_deref(), Some("Quiet words"));
                device_text_events(&client, &log).await;
                // The last text field data could not be read.
                client.text().await.unwrap_err();
                // A frame that is no message comes before the answer.
                log.lock().unwrap().invalid_payload = Some("Stray frame".into());
                client.press(HidCommand::Select).await.unwrap();
                client.close().await.unwrap();
                log.assert_closes(1).await;

                let device = mrp_fake::start_device().await;
                let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
                let mrp_creds = mrp_fake::credentials();
                let client = mrp::Client::connect(addr, &mrp_creds, &mrp_fake::options())
                    .await
                    .unwrap();
                assert_eq!(client.device_info().name, "Fake TV");
                let mut np = client.now_playing();
                tokio::time::timeout(mrp_fake::WAIT_LIMIT, np.wait_for(|n| n.title.is_some()))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(np.borrow().title.as_deref(), Some("Song"));
                let siri = client.start_siri().await.unwrap();
                let answer = mrp_fake::proto::TextInputMessage {
                    text: Some("Siri answer".into()),
                    ..Default::default()
                };
                // Sent by the device after it reads the next message.
                device.log.lock().unwrap().push = Some(mrp_fake::mrp(&answer, None, 0));
                let text = mrp_fake::proto::TextInputMessage {
                    text: Some("Siri note".into()),
                    ..Default::default()
                };
                client.send(&text).await.unwrap();
                // The reply comes after the pushed message, so that message is logged.
                client.command(mrp::Command::Pause).await.unwrap();
                drop(siri);
                client.close().await.unwrap();
                device.log.assert_closes(3).await;

                assert_no_secrets(&logs, &[&creds, &mrp_creds]);
                assert_in_logs(
                    &logs,
                    &[
                        "Nocturne",
                        "Anna",
                        "Ben",
                        "Stray frame",
                        "Song",
                        "Siri note",
                        "Siri answer",
                        // The text of a text payload of the device.
                        "Typed words",
                    ],
                    cfg!(feature = "sensitive-logs"),
                );
                // Without the feature, no line has the text of a text call,
                // or the text, the title or the bytes of a text payload of
                // the device, and a `debug` line names what was not used.
                if !cfg!(feature = "sensitive-logs") {
                    let hidden = [
                        "Quiet words",
                        "Typed words",
                        "Field title",
                        "Other version",
                        "not a plist",
                    ];
                    assert_in_logs(&logs, &hidden, false);
                    for line in [
                        "text payload not read field=\"_tiD\"",
                        "text payload not used version=2",
                    ] {
                        assert!(logs.text().contains(line), "{line}: {}", logs.text());
                    }
                }
                // Logged without its fields when the feature is off.
                assert!(logs.text().contains("sent during Siri"), "{}", logs.text());
                assert!(
                    logs.text().contains("received during Siri"),
                    "{}",
                    logs.text()
                );
                // Without the feature, nothing logs the device name. Full
                // messages with the feature can show it.
                if !cfg!(feature = "sensitive-logs") {
                    assert_in_logs(&logs, &["Fake TV"], false);
                }
            }

            /// With the filter at `info`, a `warn` line is still in its
            /// `session` span.
            async fn warn_keeps_span_at_info() {
                let (logs, _guard) = LogBuffer::capture_with("ratv=info");
                let (client, device) = tokio::io::duplex(8192);
                let device =
                    tokio::spawn(companion_fake::device_pair_setup_with_noise(device, true));
                let creds = companion::pair_stream(client, &companion::PairOptions::default())
                    .await
                    .unwrap()
                    .finish(companion_fake::PIN)
                    .await
                    .unwrap();
                tokio::time::timeout(companion_fake::WAIT_LIMIT, device)
                    .await
                    .unwrap()
                    .unwrap();
                assert_no_secrets(&logs, &[&creds]);

                let span = logs.span_of("skipped frame while waiting for pairing reply");
                let id = session_id(&span);
                assert_eq!(
                    span,
                    format!("session{{protocol=\"companion pairing\" id={id}}}")
                );
                logs.assert_all_in(&[&span]);
                assert!(!logs.text().contains("DEBUG"), "{}", logs.text());
            }

            /// Pairing, connect, task, request and Siri logs are in a `session`
            /// span with the protocol, a new id and the address. The pairing
            /// span has no address, because the pairing uses a stream.
            async fn companion_logs() {
                let (logs, _guard) = LogBuffer::capture();
                let (creds, controller) = companion_fake::pair().await;
                let log = companion_fake::Fake::default();
                let addr = companion_fake::listen(controller, log.clone()).await;
                let client = companion::Client::connect(addr, &creds, &companion_fake::options())
                    .await
                    .unwrap();
                client.press(HidCommand::Select).await.unwrap();
                let siri_options = SiriOptions::default();
                let mut siri = client.start_siri(&siri_options).await.unwrap();
                siri.send(b"Voice one").await.unwrap();
                siri.finish().await.unwrap();
                drop(client.start_siri(&siri_options).await.unwrap());
                client.close().await.unwrap();
                log.assert_closes(1).await;
                assert_no_secrets(&logs, &[&creds]);
                // Full messages with the feature can show the audio.
                if !cfg!(feature = "sensitive-logs") {
                    assert_in_logs(&logs, &["Voice one"], false);
                }

                let pairing = logs.span_of("waiting for PIN");
                let pairing_id = session_id(&pairing);
                assert_eq!(
                    pairing,
                    format!("session{{protocol=\"companion pairing\" id={pairing_id}}}")
                );
                assert_eq!(logs.span_of("paired"), pairing);

                let session = logs.span_of("connecting");
                let id = session_id(&session);
                assert_eq!(
                    session,
                    format!("session{{protocol=\"companion\" id={id} addr={addr}}}")
                );
                assert_ne!(id, pairing_id);
                // Connect, a request and Siri from the caller, and the end of the task.
                for message in [
                    "pair-verify done",
                    "connected",
                    "request id=\"_hidC\"",
                    "Siri started",
                    "Siri first audio",
                    "Siri released",
                    "Siri released on drop",
                    "connection closed",
                ] {
                    assert_eq!(logs.span_of(message), session, "{message}");
                }
                logs.assert_all_in(&[&pairing, &session]);
            }

            /// A media control flags event of the form that the connection
            /// does not use, or one that comes before the form is set, gets
            /// no `debug` line for an ignored event. An error answer to the
            /// flags fetch of a refresh gets one `debug` line. An answer
            /// without an error that comes after the refresh returned gets
            /// none for a response without a request.
            async fn media_control_logs() {
                use companion::Event;
                use companion_fake::{Held, Log, MediaEvent, MediaFetch, MediaForm};

                let (logs, _guard) = LogBuffer::capture();
                let count = |message: &str| logs.text().matches(message).count();
                let event = |form| MediaEvent {
                    form,
                    flags: Some(0x003),
                };
                let both = vec![event(MediaForm::Status), event(MediaForm::Legacy)];
                for (fetch, form, unused) in [
                    (MediaFetch::Flags, "status", MediaForm::Legacy),
                    (MediaFetch::Refuse, "legacy", MediaForm::Status),
                ] {
                    let (creds, controller) = companion_fake::pair().await;
                    // Both events come before the form is set.
                    let log = companion_fake::Fake::new(Log {
                        media_fetch: fetch,
                        media_events_before_fetch: both.clone(),
                        ..Log::default()
                    });
                    let (client_io, device_io) = tokio::io::duplex(8192);
                    let device = companion_fake::device_session(device_io, controller, log.clone());
                    companion_fake::spawn_fake(&log, device);
                    let options = companion_fake::options();
                    let client = companion::Client::connect_stream(client_io, &creds, &options)
                        .await
                        .unwrap();
                    let line = format!("media control form form=\"{form}\"");
                    assert_eq!(count(&line), 1, "{}", logs.text());
                    // The event of the form that is not in use.
                    log.lock().unwrap().media_events = vec![event(unused)];
                    log.wait(|l| l.media_events.is_empty()).await;
                    // Its answer comes after the event.
                    client.volume().await.unwrap();
                    if fetch == MediaFetch::Flags {
                        let failed = count("FetchMediaControlStatus failed");
                        log.lock().unwrap().media_fetch = MediaFetch::Error;
                        // The error answer comes before the answer that
                        // `refresh` waits for.
                        client.refresh().await.unwrap();
                        assert_eq!(count("FetchMediaControlStatus failed"), failed + 1);
                        log.lock().unwrap().media_fetch = MediaFetch::Late;
                        let mut events = client.events();
                        client.refresh().await.unwrap();
                        log.lock().unwrap().release(Held::MediaFetch);
                        let event =
                            tokio::time::timeout(companion_fake::WAIT_LIMIT, events.recv()).await;
                        assert!(matches!(event, Ok(Ok(Event::MediaControl(_)))), "{event:?}");
                    }
                    client.close().await.unwrap();
                    log.assert_closes(1).await;
                }
                assert_eq!(count("ignoring device event"), 0, "{}", logs.text());
                assert_eq!(count("response without request"), 0, "{}", logs.text());
            }

            /// Pairing, connect, task, request and Siri logs are in a `session`
            /// span with the protocol, a new id and the address.
            async fn mrp_logs() {
                let (logs, _guard) = LogBuffer::capture();
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let pair_addr = listener.local_addr().unwrap();
                let pair_log = mrp_fake::Fake::default();
                mrp_fake::spawn_fake(&pair_log, mrp_fake::pair_device(listener));
                let paired = mrp::pair(pair_addr, &mrp::PairOptions::default())
                    .await
                    .unwrap()
                    .finish(mrp_fake::PIN)
                    .await
                    .unwrap();

                let device = mrp_fake::start_device().await;
                let addr = format!("127.0.0.1:{}", device.port).parse().unwrap();
                let creds = mrp_fake::credentials();
                let client = mrp::Client::connect(addr, &creds, &mrp_fake::options())
                    .await
                    .unwrap();
                client.press(Button::Select).await.unwrap();
                // A reply that is no command result is logged, not an error.
                device.log.lock().unwrap().odd_command_reply = true;
                client.command(mrp::Command::Play).await.unwrap();
                device.log.lock().unwrap().odd_command_reply = false;
                let mut siri = client.start_siri().await.unwrap();
                siri.send(&b"Voice two"[..]).await.unwrap();
                siri.finish().await.unwrap();
                drop(client.start_siri().await.unwrap());
                client.close().await.unwrap();
                device.log.assert_closes(3).await;
                assert_no_secrets(&logs, &[&paired, &creds]);
                // Full messages with the feature can show the audio.
                if !cfg!(feature = "sensitive-logs") {
                    assert_in_logs(&logs, &["Voice two"], false);
                }

                let pairing = logs.span_of("waiting for PIN");
                let pairing_id = session_id(&pairing);
                assert_eq!(
                    pairing,
                    format!(
                        "session{{protocol=\"airplay pairing\" id={pairing_id} addr={pair_addr}}}"
                    )
                );
                assert_eq!(logs.span_of("paired"), pairing);

                let session = logs.span_of("connecting");
                let id = session_id(&session);
                assert_eq!(
                    session,
                    format!("session{{protocol=\"mrp\" id={id} addr={addr}}}")
                );
                assert_ne!(id, pairing_id);
                // Connect, a press, a send and Siri from the caller, and the end of the task.
                for message in [
                    "pair-verify done",
                    "device info received",
                    "connected",
                    "press",
                    "send",
                    "command reply without a result",
                    "Siri pressed",
                    "Siri recording",
                    "first voice packet",
                    "Siri released",
                    "Siri released on drop",
                    "connection closed",
                ] {
                    assert_eq!(logs.span_of(message), session, "{message}");
                }
                logs.assert_all_in(&[&pairing, &session]);
            }

            /// `AppleTv::connect` and `connect_missing` logs are in a `session`
            /// span with the protocol and a new id. The connection spans are
            /// inside it. A protocol that stays open keeps the first span.
            async fn apple_tv_logs() {
                let (logs, _guard) = LogBuffer::capture();
                let comp_log = companion_fake::Fake::default();
                let comp_addr =
                    companion_fake::listen(mrp_fake::controller(), comp_log.clone()).await;
                let closed = mrp_fake::RefusedPort::new().await;
                let closed_addr = closed.addr;
                let credentials = mrp_fake::credentials();
                let options = mrp_fake::options();
                let first = Endpoints::new(Some(comp_addr), Some(closed_addr));
                let tv = AppleTv::connect(&first, &credentials, &options)
                    .await
                    .unwrap();
                let device = mrp_fake::start_device().await;
                let second = Endpoints::new(
                    Some(comp_addr),
                    Some(format!("127.0.0.1:{}", device.port).parse().unwrap()),
                );
                let tv = tv
                    .connect_missing(&second, &credentials, &options)
                    .await
                    .unwrap()
                    .unwrap();
                tv.close().await.unwrap();
                comp_log.assert_closes(1).await;
                device.log.assert_closes(3).await;
                assert_no_secrets(&logs, &[&credentials]);

                let first_span = logs.span_of("one protocol failed to connect");
                let first_id = session_id(&first_span);
                assert_eq!(
                    first_span,
                    format!("session{{protocol=\"apple tv\" id={first_id}}}")
                );
                assert_eq!(logs.span_of("connection failed"), first_span);
                let second_span = logs.span_of("connected companion=true mrp=true");
                let second_id = session_id(&second_span);
                assert_eq!(
                    second_span,
                    format!("session{{protocol=\"apple tv\" id={second_id}}}")
                );
                assert_ne!(first_id, second_id);
                let text = logs.text();
                for inner in [
                    format!("{first_span}:session{{protocol=\"companion\" id="),
                    format!("{first_span}:session{{protocol=\"mrp\" id="),
                    format!("{second_span}:session{{protocol=\"mrp\" id="),
                ] {
                    assert!(text.contains(&inner), "{inner}");
                }
                // Companion stayed connected, so the second connect did not open it.
                assert!(!text.contains(&format!("{second_span}:session{{protocol=\"companion\"")));
                logs.assert_all_under(&[&first_span, &second_span]);
            }
        }
    }
}
