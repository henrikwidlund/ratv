# Design

## Context

See proposal.md - Why. This change describes code that exists; it changes none.

Current State Analysis, measured at commit `eb855fe`:

- Shared connection state: `crates/ratv/src/link.rs` – `CLOSE_LIMIT` (1 s) at
  line 14, `run_until_dropped` at 19, `CloseGuard` at 45 (sets the reason and clears waiting
  requests, also on a panic), `Link` at 71, `Batches` (removes a message from the outbox if the task
  has not taken it) at 109.
- Socket wrappers: `crates/ratv/src/tcp.rs` – keepalive time at 13, send limit at 17, `write_all`
  at 28, `close_gracefully` at 45, `connect` at 69. `clippy.toml` lines 3 to 15 ban the direct tokio
  and std connect calls and the tokio write, flush and shutdown calls.
- Options: `crates/ratv/src/options.rs` – `ClientOptions` at 14, `check` (zero limits)
  at 100, `connect_with_retry` (stall retry) at 130, `Default` at 148. `MacAddress` in
  `crates/ratv/src/mac.rs:31`; ids from the credentials in `crates/ratv/src/rng.rs:58` and `:68`.
- Companion client: `crates/ratv/src/companion/client.rs` – `EVENT_CAPACITY` (32)
  at 28, `MAX_OUTBOX` (1 MiB) at 63, `Client` at 79, drop of the last clone at 103, `Outbox::push`
  at 244, `connect` at 366, `connect_stream` at 392, the start requests at 470, `request`
  at 574, `send_request` at 602, silent timeouts at 662, `send_event` at 694, `events`
  at 777, `closed` at 848, `close` at 1302, pair verify at 1453, the task loop `run_session`
  at 1496, `dispatch` at
  1572. Pairing steps and the write helper: `crates/ratv/src/companion/io.rs`.
- Companion frames: `crates/ratv-companion/src/connection.rs` – `DEFAULT_MAX_FRAME_LEN`
  at 11, `MAX_MESSAGE_LEN` at 17, `poll_frame` at 110, `send` at 144; header in
  `crates/ratv-companion/src/frame.rs:4`; messages and `Event` in
  `crates/ratv-companion/src/message.rs` (`encode` at 54, `Message` at 71, `Event` at 900).
- MRP client: `crates/ratv/src/mrp.rs` – `MAX_OUTBOX` at 69, `MESSAGE_CAPACITY` (64) at 71, feedback
  constants at 72 and 75, `Client` at 485, drop at 510, `connect` at 635, `start`
  at 649, `DEVICE_INFO` at 668, start messages at 710, `device_info` at 769, `messages`
  at 840, `closed` at 856, `request` at 917, `send` at 957, `close` at 1323, `wait_device_info`
  at 1397, `run_session` at 1676, `read_waiting` at 1715, `feedback_timer` at 1742, `run_inner`
  at 1750, `dispatch` at 1853.
- AirPlay connections: `crates/ratv/src/airplay.rs` – `TEARDOWN_TIMEOUT` at 21, `with_port` (keeps
  the IPv6 zone) at 24, `connect` at 55, `verify` at 167, `teardown` at 236, `close_all`
  at 266, `acknowledge_events` at 347.
- AirPlay transport: `crates/ratv-airplay/src/` – `datastream.rs`
  (`HEADER_LEN` 27, `MAX_MESSAGE_LEN` 30, `poll` 103), `http.rs`
  (`MAX_HEAD_LEN` 10, `MAX_BODY_LEN` 16, `parse_with` 137 with a parse state for heads in parts),
  `channel.rs` (`acknowledge` 113), `frame.rs` (`BLOCK_LEN` 8), `rtsp.rs` (`feedback` 181).
- MRP envelope and code: `crates/ratv-mrp/src/envelope.rs`
  (`decode` 32, `error` 142, `encode` 153, `frames` 191), `crates/ratv-mrp/src/payloads.rs` and
  `generated.rs` (made by `tools/proto-gen`, checked in CI at `.github/workflows/ci.yml:49`).
- Logs: `crates/ratv/src/log.rs:14` (`session` span), the only `warn` at
  `crates/ratv/src/companion/io.rs:109`, `AppleTv` spans at `crates/ratv/src/apple_tv.rs:430` and
  `:539`, field text in `crates/ratv-mrp/src/dump.rs` (limits at 9 to 13). `Debug` that shows
  lengths only: `crates/ratv-companion/src/connection.rs:35`,
  `crates/ratv-airplay/src/channel.rs:24`, `crates/ratv-airplay/src/datastream.rs:47`. Feature
  `sensitive-logs` in `crates/ratv/Cargo.toml:40`; `tracing` is optional (line 54).

Tests that cover these capabilities:

- `crates/ratv/tests/companion.rs` – for example `request_timeout`,
  `disconnect_fails_pending_requests`, `request_not_written_is_not_sent`,
  `close_with_stop_not_written`, `write_ends_at_the_write_timeout`, `one_silent_timeout_closes`,
  `overlapping_silent_timeouts_count_once`, `zero_silent_timeouts_keep_connection`,
  `stalled_connect_starts_again_only_once`, `too_large_message_fails_and_connection_stays`,
  `connect_without_optional_answer`, `failed_connect_stops_session`, `events_close_with_connection`,
  `zero_time_limits_are_refused`, `device_id_is_sent`, `close_is_graceful`,
  `drop_of_last_clone_is_graceful`.
- `crates/ratv/tests/mrp.rs` – for example `closed_by_device`, `closed_without_feedback_answer`,
  `messages_close_with_connection`, `request_not_written_is_not_sent`,
  `write_ends_at_the_write_timeout`, `failed_setup_sends_teardown`,
  `missing_device_info_drops_connections`, `closed_before_device_info_sends_teardown`,
  `stalled_setup_starts_again`, `stalled_record_starts_again`, `close_is_graceful`,
  `drop_of_last_clone_is_graceful`.
- `crates/ratv/tests/logs.rs` (run with and without `sensitive-logs`) – session spans, the `warn`
  line at `info`, no PIN or key in any form, personal data only with the feature.
- Unit tests in `link.rs`, `tcp.rs`, `options.rs`, `mac.rs`, `rng.rs`, `airplay.rs`
  (`with_port_keeps_zone`), the `ratv-companion`, `ratv-airplay` and `ratv-mrp` modules.
- Fuzz targets: `companion`, `http`, `datastream` and `mrp`. The `companion`, `http` and
  `datastream` targets also feed their input in chunks (`chunks.rs`).
- Fake devices: `crates/ratv/tests/support/{companion_device,mrp_device,close}.rs`; they check that
  each test sees a clean close.

## Goals / Non-Goals

**Goals:**

- Specify the link behavior a caller can observe, with exact limits and error variants.

**Non-Goals:**

- The service calls on top of the links (keys, playback, services, volume, now playing, Siri): see
  `keys-and-touch`, `playback-control`, `device-services`, `volume-and-outputs`,
  `mrp-now-playing`, `companion-now-playing`, `siri-voice-input`.
- The error helpers (`is_closed`, `is_transient`, `mrp_device_code` and others): see `error-model`.
- Pairing and the frame cipher: see `hap-pairing`. `AppleTv` routing: see `apple-tv-handle`.

## Decisions

The decisions are recorded as ADRs 0007 to 0013 (see adr.md): one background task per connection
with a bounded outbox, a time limit on every socket operation, a clean close within 1 s, reconnects
owned by the caller, `tracing` with `session` spans, no personal data in logs, and committed
generated MRP code.

Bounds of the current code:

| Bound | Value | When exceeded |
|---|---|---|
| Outbox of a client | 1 MiB (can grow by one message) | `Error::QueueFull`, not sent |
| Request answer | `timeout`, default 5 s | `SendTimeout` (not sent) or `NoAnswer` |
| Connect step | `connect_timeout`, else `timeout` | `Error::Timeout` (Companion pair verify: `PairingStep`); with `stall_timeout`: one new try |
| Write | `write_timeout`, default 10 s | connection ends with `Error::Timeout` |
| Clean close, TEARDOWN | 1 s | sockets dropped |
| Companion received frame | 1 MiB | connection ends, `FrameTooLarge` |
| Companion sent message | 16,777,199 bytes | `FrameTooLarge`, not sent |
| Companion silent timeouts | 2 in a row | connection ends, `NoAnswer("requests")` |
| Companion event channel | 32 events | `RecvError::Lagged` |
| MRP feedback | every 2 s, 10 s unanswered | connection ends, `NoAnswer("feedback")` |
| MRP message channel | 64 messages | `RecvError::Lagged` |
| AirPlay HTTP head / body | 16 KiB / 1 MiB | connection ends |
| AirPlay data stream message | 32 bytes to 4 MiB | connection ends, `TooLarge` |
| Log field text | depth 8, 256 fields, strings 128 bytes | shown as bytes, `...`, or length |

## Risks / Trade-offs

Failure Mode Analysis (connection, shutdown, wire parsers):

- [Device stops reading] → each write ends at `write_timeout`; the outbox is bounded at 1 MiB.
- [Device stops answering, TCP stays up] → Companion silent timeouts; MRP feedback check; TCP
  keepalive and, on Linux and Android, the 25 s send limit.
- [Device sends a huge length] → frame, head, body and data stream limits end the connection.
- [Close waits on a device that does not read] → every clean close step is bounded by 1 s;
  Companion `close` first waits at most `timeout` for the `_sessionStop` answer.
- [Last clone dropped while the runtime shuts down] → the task is dropped; sockets close without a
  clean close. Callers that need the clean close call `close`.
- [Invalid MRP message in the data stream] → a length prefix or `ProtocolMessage` header that cannot
  be decoded ends the whole connection, also when only one message is bad (`frames` in
  `crates/ratv-mrp/src/envelope.rs`). A payload that cannot be decoded does not change the state; a
  now playing or volume payload that cannot be decoded is logged at `debug` (`State::apply` in
  `crates/ratv/src/mrp.rs`). During connect, a device info payload that cannot be decoded fails
  `connect` (`wait_device_info`).

Differences between docs and code found while writing: `README.md` "Logging" names frames skipped
while waiting for a pairing reply as an example for `warn`, but the code logs a skipped `NO_OP`
frame at `debug` and only other frame types at `warn`. The specs follow the code.
`docs/ARCHITECTURE.md` says that a request that "was sent" and gets no answer fails with
`Error::NoAnswer`; the code means a request that left the outbox. Points where
the code is easy to misread, and where the specs follow the code: an MRP payload that cannot be
decoded does not end the connection; a Companion frame that cannot be decrypted ends it; a timeout
in Companion pair verify comes as `Error::PairingStep`; only some Companion log lines give the size;
the TCP send limit is on Linux and Android, and the keepalive probe values apply only on some
systems.

## Migration Plan

Nothing to migrate. Verification target: the existing unit tests, fake-device tests, the log test
(with and without `sensitive-logs`) and the fuzz targets listed above, built with the feature sets
of `openspec/config.yaml`.
