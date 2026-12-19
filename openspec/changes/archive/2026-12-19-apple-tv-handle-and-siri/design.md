# Design

## Context

See proposal.md - Why. This change records behavior that exists; it changes no code.

Current State Analysis, measured at commit `eb855fe`:

**`AppleTv` handle** (`crates/ratv/src/apple_tv.rs`, built only with `companion` and `mrp`,
`crates/ratv/src/lib.rs:51-52` and `:79-80`):

- `Protocol` and its `Display`: `apple_tv.rs:83-99`.
- `AppleTv` struct, with the protocol table in its rustdoc: `apple_tv.rs:334-398`.
- `connect`: `apple_tv.rs:415-432`; option check first (`:420`), both protocols in parallel
  through `connect_clients` (`:1811-1834`), errors kept per protocol by `split` (`:1845-1857`),
  first error by `first_error` (`:1837-1842`).
- `from_clients`: `apple_tv.rs:448-459`. `connect_missing`: `apple_tv.rs:527-581`.
  `assemble`, which starts the merge task with Companion: `apple_tv.rs:585-613`.
- `is_open`, `connect_error`, `companion()`, `mrp()`: `apple_tv.rs:624-666`.
  `need_companion` and `need_mrp` give `NotConnected`: `apple_tv.rs:668-676`.
- `route`, the "A, else B" rule: `apple_tv.rs:678-700`. `key_route`: `apple_tv.rs:702-711`.
  Key mapping to Companion HID and MRP buttons: `apple_tv.rs:170-220`.
- `start_siri` routing: `apple_tv.rs:1443-1462`.
- `close`: `apple_tv.rs:1653-1673`. `is_connected`: `apple_tv.rs:1700-1707`. `refresh`:
  `apple_tv.rs:1709-1754`. `closed`, `closed_protocol` and `closed_of`: `apple_tv.rs:1756-1808`.
- Client refresh: `crates/ratv/src/companion/client.rs:1008-1062` (with
  `refresh_checks_connection`), `crates/ratv/src/mrp.rs:794-814`.

**Error model** (`crates/ratv/src/error.rs`):

- `Argument`: `error.rs:1-61`. `Error`: `error.rs:63-179`. `PairingStep` text helper `Skipped`:
  `error.rs:181-198`.
- `EHOSTDOWN` per target: `error.rs:200-257`; `io_network_down`: `error.rs:259-268`.
- `root_cause`: `error.rs:277-290`. Checks: `is_closed` `:311`, `is_refused` `:320`,
  `is_timeout` `:332`, `is_not_reading` `:346`, `is_network_down` `:359`, `is_transient`
  `:397-455`, `is_rejected` `:463`, `mrp_device_code` `:483`, `is_too_large` `:497`, `is_auth`
  `:511`, `is_other_device` `:531`, `is_not_sent` `:585-605`.
- Protocol crate errors: `crates/ratv-hap/src/error.rs`, `crates/ratv-companion/src/error.rs`,
  `crates/ratv-mrp/src/error.rs`, `crates/ratv-airplay/src/error.rs`, and the codec errors in
  `crates/ratv-codec/src/{tlv8,opack,bplist}.rs`. The `ratv-airplay` `Error` derives only `Debug`
  and `thiserror::Error` (`crates/ratv-airplay/src/error.rs:2`): it is not `Clone`, `PartialEq` or
  `Eq`, so the spec names only the errors of `ratv-hap`, `ratv-companion`, `ratv-mrp` and
  `ratv-codec`.

**Siri** (built only with `companion` and `mrp` for `ratv::Siri`):

- `ratv::Siri`: `crates/ratv/src/siri.rs:17-133`.
- Companion: `crates/ratv/src/companion/siri.rs`: `PACKETS_PER_EVENT` `:13`, `start_siri`
  `:75-116`, `send` `:136-149`, `push_pcm` `:158-177`, `finish` `:203-242`, `ended` `:252-254`,
  `check_ended` `:258-273`, `send_events` (pacing) `:282-331`, `packet_size` `:335-337`,
  `Debug` `:349-359`, `Drop` `:361-372`. The `_siriEndpoint` answer and count:
  `crates/ratv/src/companion/client.rs:1657-1668`. Release request: `client.rs:588-597`.
  Messages: `crates/ratv-companion/src/message.rs:777-895`.
- MRP: `crates/ratv/src/mrp.rs`: `MAX_PENDING` `:83`, `Siri` `:84-113`, `send` `:132-140`,
  `push_pcm` `:148-155`, `finish` `:166-206`, `send_pending` `:227-255`, `Debug` `:258-271`,
  `Drop` `:273-289`, release `:966-971`, `start_siri` `:984-1021`, `voice_device` `:1023-1043`,
  recording count `:1526-1537`. Messages: `crates/ratv-mrp/src/messages.rs:412-481`. Opus
  encoder: `crates/ratv-mrp/src/voice.rs`.

**Tests that cover these capabilities:**

- Handle: `crates/ratv/tests/both.rs` (`zero_time_limits_are_refused`,
  `closed_protocol_skips_closed_protocol`, `refresh_asks_both`,
  `refresh_returns_companion_error_first`, `close_and_drop_are_graceful`);
  `crates/ratv/tests/mrp.rs` (`apple_tv_volume_argument_first`,
  `apple_tv_connects_missing_protocol`, `closed_protocol_names_protocol`,
  `apple_tv_refresh_mrp_only`, `from_clients_uses_given_client`,
  `from_clients_waits_from_mrp_connect`, `apple_tv_falls_back_to_mrp`,
  `apple_tv_fails_when_nothing_connects`, `refresh_*`); `crates/ratv/tests/companion.rs`
  (`apple_tv_from_companion_client`, `apple_tv_connects_missing_companion`, `refresh_*`);
  unit tests `no_endpoints`, `key_mapping` in `apple_tv.rs:1859-1930`.
- Errors: 18 unit tests in `error.rs:608-1085`, among them `display`, `is_transient`,
  `checks_use_cause_of_pairing_step` and `host_down_is_network_down`.
- Siri: `crates/ratv/tests/companion.rs` (`siri`, `siri_release_not_written_is_sent_later`,
  `siri_audio_kept_when_outbox_full`, `siri_kept_over_close`, `siri_off_fails_before_start`,
  `siri_endpoint`, `siri_endpoint_before_audio`, `siri_dropped_after_endpoint`,
  `siri_ended_then_closed`, `siri_without_audio`, `siri_ptt_flags`, `siri_packet_too_large`,
  `siri_pcm`, `apple_tv_siri_uses_companion`, `drop_after_siri_is_graceful`);
  `crates/ratv/tests/mrp.rs` (`siri`, `siri_kept_over_close`, `siri_packet_too_large`,
  `siri_in_task`, `siri_without_audio`, `siri_debug_logs`, `siri_not_recording`, `siri_pcm`,
  `apple_tv_siri_without_companion_uses_mrp`, `drop_after_siri_is_graceful`);
  `crates/ratv/tests/logs.rs` (messages during Siri); the encoder test in
  `crates/ratv-mrp/src/voice.rs:99-139`. The fuzz target `fuzz/fuzz_targets/companion.rs` reads
  the Siri status. On a device, the `remote` example (`siri=`, `siri_pcm=`, `siri_mrp_pcm=`) and
  the `voice_probe` example check Siri.

## Goals / Non-Goals

**Goals:**

- Specify the handle, the errors and Siri as a caller sees them at `eb855fe`.

**Non-Goals:**

- Key, playback, service and volume behavior: `keys-and-touch`, `playback-control`,
  `device-services`, `volume-and-outputs`. Now playing: `merged-now-playing`.
- Outbox, time limits and close details: `connection-lifecycle`. Log lines:
  `logging-and-privacy`. Pairing: `hap-pairing`.

## Decisions

The decisions that hold for future changes are ADRs 0014 to 0017 (see adr.md). Choices of the
specs that are not ADRs:

- **Argument errors before state errors.** Each call checks its arguments first (recorded in
  commit `71e026d`). Alternative: check the connection first. Rejected (reconstructed): the same
  bad argument would give different errors on each protocol and state. `71e026d` states the rule
  but gives no reason.
- **No fallback to MRP after `SiriDisabled`.** Reason (reconstructed): the flag comes from the
  device settings, and the rustdoc of `mrp::Client::start_siri` says that the device does not
  record when Siri is off; the rustdoc of `Error::SiriNotRecording` says that Siri may be off.
  MRP would not record and would end with `SiriNotRecording`. No commit gives a reason; see
  ADR 0016.
- **Per-protocol Siri flag.** `SiriActive` is checked per client connection, so a Companion and
  an MRP `Siri` can exist at the same time when a caller starts them on the clients.

## Risks / Trade-offs

Failure Mode Analysis (connection, Siri audio streaming, public API):

- [A caller keeps the old handle after `connect_missing`] → the docs say to replace it and not to
  close it; the old handle shares the open protocols.
- [`connect_missing` fails and `closed` returns at once] → the docs say to wait before the next
  try.
- [The device does not read the Siri release] → the release skips the outbox limit, and after
  `SendTimeout` it is queued again without a time limit.
- [A late endpoint of an earlier session] → an endpoint before the first audio does not end the
  session (`660062a`).
- [MRP voice on tvOS 27.2 and 27.2.1] → the device records but drops the audio; the library
  cannot fix it, and `AppleTv` uses Companion first.
- [A caller closes the connection right after `finish`] → Siri may not answer; the docs say to
  keep it open for about 20 s.

Notes on the docs and the code, found while writing:

- `AppleTv::start_siri` docs say: "Over MRP, audio is kept until the device records, see
  `Error::SiriNotRecording`". The code matches, and the specs include `SiriNotRecording`.
- The Siri audio pacing and release delay that were tried and removed were the optional MRP
  pacing and release delay (`3c75806`, removed in `5a5e6bb`). Companion sends its events no
  faster than real time. The specs and ADR 0016 follow the code.
- The rustdoc of `Siri::Mrp` (`crates/ratv/src/siri.rs:20-21`) names both the tvOS versions that
  hear MRP Siri audio and those that do not. The rustdoc of `mrp::Client::start_siri`
  (`crates/ratv/src/mrp.rs:981`) names only tvOS 27.2 and 27.2.1, which do not hear it. The spec
  states each doc as it is.
- `Error::is_rejected` does not look through pairing steps, unlike the eight checks that use
  `root_cause`. `is_too_large`, `is_not_sent` and `mrp_device_code` do not look through them
  either. Its docs do not name pairing steps, so the code and docs agree; the spec states it.

## Migration Plan

Nothing to migrate. Verification target: the tests above, with all features and with the
feature sets of `CONTRIBUTING.md`; `openspec validate --strict` for this change.
