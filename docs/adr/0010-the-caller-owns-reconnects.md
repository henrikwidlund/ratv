# ADR 0010 — The caller owns reconnects

|                |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| **Status**     | Accepted                                                           |
| **Supersedes** | — (none)                                                           |
| **Date**       | 2026-12-19                                                         |
| **Deciders**   | `@henrikwidlund`                                                   |
| **Related**    | [ADR 0008](0008-every-socket-operation-has-a-time-limit.md), `apple-tv-handle`, `connection-lifecycle`, `error-model`, [change](../../openspec/changes/archive/2026-12-19-connections-and-logs/), [README.md](../../README.md), `e5d9182`, `32215a5` |

## Context

Connections to an Apple TV close for many reasons: the device sleeps, the network drops, the user
connects another remote with the same credentials. A library could reconnect by itself, with an
explicit connection state machine, backoff and replay of state.

## Decision

The library does not reconnect by itself. It reports the close and gives the tools to connect
again:

- `closed` and `closed_protocol` return when a connection closes, with the reason.
- `Error::is_closed`, `Error::is_transient` and the other helpers tell the caller what kind of
  failure it was (see `error-model`).
- `AppleTv::connect_missing` connects only the protocols that are not open and returns a new
  handle.

The only automatic new try is inside one connect call: a connect step that stalls starts the
connect one more time (`ClientOptions::stall_timeout`, `e5d9182`).

Reason: this is a decision of the maintainer. An explicit connection state machine with
reconnects is a new feature that has not been chosen. Until then, the host does the reconnect with
the calls above (README "Connections", `32215a5` for `connect_missing`).

Alternatives considered:

- **Reconnect inside the library.** Not chosen: an Apple TV reconnect needs pair-verify again, and
  the caller already handles it with `is_closed` and `is_not_sent` (maintainer choice of 2026-11-25:
  "Apple TV reconnect needs pair-verify again, caller handles it"). It would also need a state
  machine (the maintainer agreed on 2026-11-27). Not chosen (reconstructed), also: it would need
  backoff rules and a way to replay subscriptions, and it would hide failures that a host wants to
  show. Hosts differ in what they want: a driver may want to show "disconnected" at once, wait for
  the network, or pause reconnects while the device sleeps. It can be proposed as a new change.

## Consequences

**Positive**

- The library stays small, and each close is visible to the host with its reason.
- A host keeps full control of when and how often it connects.

**Negative / costs**

- Every host must write its own reconnect loop, including a wait after a failed `connect_missing`,
  because `closed` then returns at once.
