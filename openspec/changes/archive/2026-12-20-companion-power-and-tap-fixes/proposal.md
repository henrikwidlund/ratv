# Proposal

## Why

Four Companion calls and one DNS helper do something a caller does not expect:

- When the first down event of a Companion `double_tap` is not sent, for example because the
  outbox is full, the call still queues an up event. The device gets a release without a press.
- `turn_on` on a closed connection first waits up to 6 s after a sleep, and only then fails with
  `Error::Closed`.
- `turn_off` sets the start of the sleep to now, also when an asleep event already gave an
  earlier start. Then `turn_on` waits longer than needed.
- `refresh` asks for the power state when the device did not answer the now playing fetch, but
  does not use the answer. `last_power_state` stays `Unknown` when the answer of the connect was
  unknown.
- The DNS writer cuts a label longer than 63 bytes at byte 63, also in the middle of a UTF-8
  char. The label in the query is then not valid UTF-8.

## What Changes

- Companion `double_tap` queues no up event when its first down event was not sent
  (`Error::is_not_sent`). This supersedes the exception in ADR 0021 (new ADR 0033).
- `turn_on` fails at once with `Error::Closed` when the connection is closed.
- `turn_off` keeps a known sleep start. `turn_on` clears it when its press works.
- The power state answer of `refresh` sets `last_power_state` as a `power_state` answer does.
- The DNS writer cuts a long label to at most 63 bytes at a char boundary.

Not a breaking change: no signature changes.

Protocol messages: the Companion `_hidC` request (`double_tap`, `turn_on`, `turn_off`),
`FetchAttentionState` (`refresh`), and mDNS queries (labels). Only failure paths and timing
change. The `turn_on` wait after a known sleep start is the tvOS 27 rule from the existing spec
(device-services); a test with a real Apple TV on tvOS 27.3 checks the shorter wait (tasks.md).

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `keys-and-touch`: the `double_tap` guard sends no release without a press.
- `device-services`: `turn_on` on a closed connection, the sleep start of `turn_off`, and the
  power state from `refresh`.
- `device-discovery`: long labels are cut at a char boundary.

## Impact

- Code: `crates/ratv/src/companion/client.rs` (`double_tap`, `turn_on`, `turn_off`, `refresh`,
  rustdoc of `last_power_state`), `crates/ratv-discovery/src/dns.rs` (`write_label`).
- Tests: `crates/ratv/tests/companion.rs`, unit tests in `crates/ratv-discovery/src/dns.rs`.
- Docs: `docs/adr/0033-…` and the ADR index, `CHANGELOG.md`.
