# ADR 0032 — Tests wait for events, with one limit

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted                                                         |
| **Supersedes** | — (none)                                                         |
| **Date**       | 2026-12-19                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0009](0009-connections-close-cleanly-within-one-second.md), `quality-gates`, [change](../../openspec/changes/archive/2026-12-19-build-and-quality/), [wait_limit.rs](../../crates/ratv/tests/wait_limit.rs), [CONTRIBUTING.md](../../CONTRIBUTING.md), `e24bcfc`, `f1abd7b`, `0f4b65b`, `5975b30` |

## Context

The tests of `ratv` run the clients against fake devices over TCP and over in-memory streams, on
four CI platforms (`ci.yml`). A fake device that drops its socket with unread data sends a reset
(`0f4b65b`, `crates/ratv/tests/support/close.rs`).

## Decision

- A test waits for a value or event, not for a fixed time, except a wait that checks that
  something does not come, or a delay that the test needs on purpose.
- A wait for something that must come uses `WAIT_LIMIT` (15 s). The unit tests and the fakes
  use the same value.
- Any other limit has a `// Own limit: <reason>` comment, and a wait with no limit has a
  `// No limit: <reason>` comment. `crates/ratv/tests/wait_limit.rs` checks both.
- A test on an in-memory stream that depends on timers uses a paused clock.
- Fake devices bind to the loopback address only.
- A fake device that closes first closes cleanly (shuts down its write side, reads for at most 1 s),
  unless the test asks for a reset on purpose, and a fake fails the test when a client session
  started and the test did not check the closes or turn that check off with a reason.

Reason: `e24bcfc` makes the fakes keep their logs in `Watched`, which notifies on each write,
"so tests wait for events and not for fixed times", and makes in-memory tests use a paused
clock. `f1abd7b` adds one shared 15 s `WAIT_LIMIT` for waits that must end, checked by
`crates/ratv/tests/wait_limit.rs`. The comment on `WAIT_LIMIT` in `crates/ratv/src/lib.rs` says
the limit is long "so that slow machines pass too", and a wait that works ends when the thing
comes. `0f4b65b` and `crates/ratv/tests/support/close.rs` give the reason for the clean close of
the fakes: a dropped socket with unread data sends a reset. `5975b30` writes the rules into
CONTRIBUTING.

Reason for the limit on every wait: a test must fail, not hang, when a time limit of the client
breaks. The maintainer chose this on 2026-12-03, after tests hung three times; the CI job time
limit is only the last guard ("Wrap the 6 sites in timeout(WAIT_LIMIT). ... CI job limit is the
last guard.").

Reason (reconstructed) for loopback only: the fakes bound loopback from the start, and no source
gives the reason for that. A bind to all interfaces opens a firewall prompt on macOS; on
2026-11-23 the maintainer asked to be told before anything opens a port for incoming traffic.
Tests need no other address.

## Consequences

- A new kind of wait in a test needs either `WAIT_LIMIT` or one of the two comments, or the wait
  limit test fails.
- `wait_limit.rs` reads the code as text and has known limits, listed in its first comment. A
  wait in a form it does not see is found only in review.
- A test that ends a client session must check how the client closed, or turn that check off
  with a reason.
