# ADR 0007 — One background task per connection

|                |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| **Status**     | Accepted                                                           |
| **Supersedes** | — (none)                                                           |
| **Date**       | 2026-12-19                                                         |
| **Deciders**   | `@henrikwidlund`                                                   |
| **Related**    | [ADR 0002](0002-protocol-crates-are-sans-io.md), [ADR 0008](0008-every-socket-operation-has-a-time-limit.md), `connection-lifecycle`, `companion-connection`, `mrp-connection`, [change](../../openspec/changes/archive/2026-12-19-connections-and-logs/), [docs/ARCHITECTURE.md](../ARCHITECTURE.md), `19fa9e2`, `71e026d` |

## Context

A Companion or MRP connection is used by many callers at the same time: button presses, playback
calls, now playing readers, Siri. The device also sends data at any time, and each request must
get its own answer. The protocol crates do no I/O (ADR 0002), so the `ratv` crate must decide who
owns the sockets.

## Decision

Each `companion::Client` and `mrp::Client` starts one background task that owns the sockets of
its connection. Clones of a client share this task.

- A call encodes its message into the outbox of the client and wakes the task. The outbox has a
  limit of 1 MiB; above it a call fails with `Error::QueueFull`. A few messages that end an action
  skip the limit; `connection-lifecycle`, `keys-and-touch` and `siri-voice-input` name them.
- The task writes the outbox and gives each answer to the call that waits for it: by `xid` for
  Companion, by identifier for MRP.
- Device data goes to callers on `watch` channels (state such as now playing and volume) and
  `broadcast` channels (Companion events, MRP messages).
- A request that is still in the outbox at its time limit is removed and fails with
  `Error::SendTimeout`; one that left the outbox fails with `Error::NoAnswer` or
  `Error::Disconnected`. So a caller knows whether the message may have been sent.

Reason (reconstructed): the reason is not written down. The most likely reason, based on the
design in `docs/ARCHITECTURE.md` "Tasks": one owner of the sockets keeps the order of writes,
needs no lock around a socket, and lets many callers share one connection; a `watch` channel gives
each reader the latest state without a queue that can grow.

The 1 MiB outbox limit came with `19fa9e2`; `71e026d` says "Requests removed from the outbox give
SendTimeout/Closed (not sent)".

Alternatives considered:

- **A lock around the socket, each caller writes and reads.** Rejected (reconstructed): answers
  and events arrive in any order, so one reader must dispatch them anyway.
- **An unbounded channel to the task.** Rejected: a caller loop could grow the queue without an
  end (choice of the maintainer, 2026-11-23: "Public calls keep the limit, so a caller loop cannot
  grow the queue without end."). Reason (reconstructed) for the same choice: a device that stops
  reading would make memory grow without a limit.

## Consequences

**Positive**

- Calls from many tasks are safe and need no coordination by the caller.
- Every queue is bounded, and a caller can tell a message that was never sent from one that may
  have been sent (`Error::is_not_sent`).

**Negative / costs**

- A clone keeps the connection open; closing needs `close` or the drop of every clone, including the
  guards that hold one (see `keys-and-touch` and `siri-voice-input`).
- A slow `broadcast` receiver loses old items (`RecvError::Lagged`).
