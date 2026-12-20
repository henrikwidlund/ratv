# Design

## Context

Current State Analysis at commit `5c20e94`:

- `companion::Client::double_tap` (`crates/ratv/src/companion/client.rs:901`) makes a
  `ButtonHold` guard with `armed: true` before it queues anything, and runs four `button` calls
  with `try_join!`. When the first down event fails at once (`Error::QueueFull`, `Error::Closed`),
  `try_join!` returns before the other events are queued, and the guard queues an up event that
  skips the outbox limit.
- `turn_on` (`client.rs:1262`) sleeps for `wake_wait` before `press(HidCommand::Wake)`. On a closed
  connection, the press then fails with `Error::Closed`, up to 6 s later.
- `turn_off` (`client.rs:1271`) sets `asleep_at` to now after the press. `power_event`
  (`client.rs:274`) keeps a sleep start that is already known (`get_or_insert_with`).
- `refresh` (`client.rs:1039`) sends `FetchAttentionState` when the probe is `PROBE_POWER` and
  drops the answer. `power_answered` (`client.rs:331`) stores the connect answer.
- `write_label` (`crates/ratv-discovery/src/dns.rs:125`) cuts at `label.len().min(63)`. Instance
  names come from the caller of `Query` and from parsed answers
  (`crates/ratv-discovery/src/collector.rs:285`).

## Goals / Non-Goals

**Goals:**
- The five points of the proposal.

**Non-Goals:**
- A `double_tap` whose first down event was sent but a later event failed: the guard still
  queues one up event.
- Labels that the parser read with `from_utf8_lossy`: no change to the parser.

## Decisions

- **double_tap:** each event future maps its error to `(Error, bool)`, where the bool is true for
  the first down event. When the error comes from the first down event and `is_not_sent` is true,
  the guard is disarmed. The first down event is queued on its first poll, before the other
  events; when it fails there, no other event was queued. When it timed out in the outbox
  (`SendTimeout`), it was removed, and the events after it are still queued and end with an up
  event. Alternative: a `Cell` flag set inside the first future. Rejected: the tagged error needs
  no shared state and no allocation.
- **turn_on:** check `link.is_open()` before the wait and return `Error::Closed`. A connection
  that closes during the wait still fails in the press.
- **turn_off:** `get_or_insert_with(Instant::now)`, the same rule as `power_event`. An awake,
  screensaver or idle event clears the start. The awake event comes about 5 s after a Wake, so
  `turn_on` also clears the start when its press works; a `turn_off` right after it then starts a
  new sleep. A Wake that the device ignored was sent at least 6 s after the sleep start, so a
  later `turn_on` with no wait is not too early.
- **refresh:** the answer goes to `power_answered`, the same path as the connect answer. A
  decode error is logged at debug level and `refresh` still returns `Ok`, because the device
  answered.
- **DNS:** `str::floor_char_boundary(63)` (stable since Rust 1.91; MSRV is 1.100).

Public API: no new items, no signature changes. Not a breaking change.

Bounds: none new. A label stays at most 63 bytes.

## Risks / Trade-offs

- [The device needs a Wake more than 6 s after the asleep event, not after `turn_off`] → The
  existing rule counts from the start of the sleep; the event marks that start. The test with a
  real Apple TV in tasks.md checks it.
- [A `turn_off` right after a `turn_on`, before the awake event] → `turn_on` clears the start
  when its press works, so this `turn_off` records a new start. Test
  `turn_off_after_turn_on_starts_new_sleep`.
- [A `double_tap` whose first down event timed out in the outbox, and whose later events were
  never sent either] → Each later event is still in the outbox and is sent in order, ending with
  an up event; a close drops them all, so no key stays down.
- [The DNS cut is up to 3 bytes shorter for a label with multi-byte chars] → Such a label is
  longer than 63 bytes, so it never matched a device name anyway.

## Migration Plan

Verification: tests against the fake Companion device in `crates/ratv/tests/companion.rs`
(`double_tap_not_pressed_sends_no_release`, `turn_on_closed_fails_at_once`,
`turn_off_keeps_known_sleep_start`, `turn_off_after_turn_on_starts_new_sleep`,
`refresh_power_answer_sets_last_power_state`), and unit tests
in `crates/ratv-discovery/src/dns.rs` (`long_label_is_cut_at_char_boundary`,
`label_is_a_utf8_prefix`), built with all features and with the feature sets of the project
context. The fuzz target `fuzz/fuzz_targets/dns.rs` already calls `write_label` through the
follow-up queries; the writer is not a parser, so no fuzz target change. A test with a real Apple
TV checks the `turn_on` timing (tasks.md).
