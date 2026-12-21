# ADR 0008 — Every socket operation has a time limit

|                |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| **Status**     | Accepted                                                           |
| **Supersedes** | — (none)                                                           |
| **Date**       | 2026-12-19                                                         |
| **Deciders**   | `@henrikwidlund`                                                   |
| **Related**    | [ADR 0009](0009-connections-close-cleanly-within-one-second.md), [ADR 0010](0010-the-caller-owns-reconnects.md), `connection-lifecycle`, [change](../../openspec/changes/archive/2026-12-19-connections-and-logs/), [clippy.toml](../../clippy.toml), [crates/ratv/src/tcp.rs](../../crates/ratv/src/tcp.rs), `f69fb31`, `5c33e1e`, `7e25a27`, `e5d9182`, `dc7af31` |

## Context

An Apple TV can stop reading, stop answering, or lose power without closing the TCP connection.
Without a limit, a connect, a write or a close can then wait forever, and the host hangs with it.
Earlier, each caller of the clean close wrapped it in a timeout by hand (`f69fb31`).

## Decision

Every connect, write and clean close on a device socket goes through one of three wrappers in
`crates/ratv/src/tcp.rs`, each with a time limit:

- `tcp::connect`: connect with a limit, no Nagle delay, TCP keepalive (and a send limit on Linux
  and Android).
- `tcp::write_all`: write and flush within a limit: `ClientOptions::write_timeout` (default 10 s) on
  an open connection; during connect the step limit can end the write sooner; 1 s (`CLOSE_LIMIT`)
  for TEARDOWN; `PairOptions::timeout` in pairing.
- `tcp::close_gracefully`: shut down the write side and read until the device closes, within a
  limit.

`clippy.toml` bans the direct tokio and std connect calls and the tokio write, flush and shutdown
calls, so CI fails when code bypasses the wrappers. Each connect step has
`ClientOptions::connect_timeout` (default: `timeout`), and a stalled step can start the connect one
more time (`stall_timeout`). Zero limits are refused.

Reason: `f69fb31` says the limit was built into `close_gracefully` and the direct shutdown call
blocked "so no close can wait without a limit". `5c33e1e` blocks the direct calls "so device I/O
goes through the tcp wrappers with a time limit". The `clippy.toml` reasons say the same for each
call. `7e25a27` adds `write_timeout`; `e5d9182` adds the stall retry; `dc7af31` adds the first
write timeout.

Alternatives considered:

- **Limits at each call site.** Rejected: a new call site can forget the limit. `f69fb31` replaced
  the limits by hand around the clean close with a limit in the wrapper, because "each caller
  wrapped it in a timeout by hand"; the maintainer agreed on 2026-12-02 that rules kept only by
  hand get missed.
- **Rely on TCP keepalive only.** Rejected: keepalive may not run while sent data waits for an
  acknowledgement (comment at `tcp::connect` in `crates/ratv/src/tcp.rs`). Rejected
  (reconstructed), also: it does not help when the device is alive but does not read.

## Consequences

**Positive**

- No connect, write or close can block without a limit. The `disallowed-methods` list in
  `clippy.toml` keeps library I/O on the wrappers. The tests follow the same idea for their own
  waits, checked by `crates/ratv/tests/wait_limit.rs`.
- On most systems, a dead device is found in about 25 s.

**Negative / costs**

- A slow but alive device can be cut off when it needs longer than the limits; callers can raise
  them in `ClientOptions`.
- Test files with fake devices must allow the banned methods at their crate root.
