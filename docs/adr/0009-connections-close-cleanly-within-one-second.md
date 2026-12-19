# ADR 0009 — Connections close cleanly within one second

|                |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| **Status**     | Accepted                                                           |
| **Supersedes** | — (none)                                                           |
| **Date**       | 2026-12-19                                                         |
| **Deciders**   | `@henrikwidlund`                                                   |
| **Related**    | [ADR 0007](0007-one-background-task-per-connection.md), [ADR 0008](0008-every-socket-operation-has-a-time-limit.md), `connection-lifecycle`, [change](../../openspec/changes/archive/2026-12-19-connections-and-logs/), [docs/ARCHITECTURE.md](../ARCHITECTURE.md), `9a76366`, `f1abd7b`, `f69fb31`, `36f59c5` |

## Context

A socket that is closed while unread data waits can send a TCP reset, for example on Windows
(`9a76366`). The device can then lose the last bytes the library sent, such as the AirPlay
TEARDOWN or a button release. Earlier, the drop of the last client aborted the background task,
which had the same effect (`f1abd7b`). But a close must not hang on a device that
does not read.

## Decision

A connection closes cleanly, bounded by 1 s (`CLOSE_LIMIT`), in these cases:

- `close`, and the drop of the last clone: MRP sends the rest of the outbox and TEARDOWN; Companion
  sends the session stop, and `close` waits up to `timeout` for its answer (the drop does not
  wait). Then the task shuts down the write side and reads until the device closes. The drop does
  this in the background while the runtime runs; a task that still runs after 1 s is dropped.
- A task that ends with an error first sets the reason, then closes cleanly, without TEARDOWN.
- A connect that fails before the background task starts closes what it opened (MRP sends
  TEARDOWN after pair verify). A Companion connect that fails after the task started, at a start
  request, drops the client, and the task closes as on the drop of the last clone.

Two cases drop the sockets at once, without a clean close: a connect step that stalls before the
background task starts, so that the new try does not wait, and a connect future that the caller
drops before the background task starts.

Reason: `9a76366` says a socket closed with unread data "sends a reset on Windows, and the device
can lose the last bytes, such as the AirPlay TEARDOWN". `f1abd7b` says that the drop "aborted the
background task, so the device got a reset and could lose data". `f69fb31` makes the 1 s limit the
same for every close. `36f59c5` set the Companion shutdown limit to 1 s.

Alternatives considered:

- **Abort the task on drop.** Rejected: `f1abd7b` replaced it, because the device "got a reset
  and could lose data".
- **Close without a limit.** Rejected: see
  [ADR 0008](0008-every-socket-operation-has-a-time-limit.md).

## Consequences

**Positive**

- The device reads every message sent before the close, also the last release and TEARDOWN.
- A host can rely on a close with a known end. MRP `close` ends within about 1 s after the outbox
  is written. Companion `close` first waits up to `timeout` for the `_sessionStop` answer; the
  clean close after the outbox is written takes at most 1 s.

**Negative / costs**

- A drop cannot wait for the close; callers that need to know it is done call `close`.
- When the runtime shuts down right after a drop, the clean close may not run.
- Fake devices in tests must check the clean close; they fail a test that does not.
