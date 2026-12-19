# ADR 0021 — A pressed key is always released

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0007](0007-one-background-task-per-connection.md), [ADR 0009](0009-connections-close-cleanly-within-one-second.md), `keys-and-touch`, `siri-voice-input`, [change](../../openspec/changes/archive/2026-12-19-remote-control/), [docs/ARCHITECTURE.md](../ARCHITECTURE.md) ("Tasks"), `dc7af31`, `333b930`, `71e026d`, `8c73ffe` |

## Context

A key press and a touch are two events: down and up. If the up event never reaches the device, the
device can keep the key or the finger down (`8c73ffe` for the key, `dc7af31` for the finger). The up
event can be lost in several ways:

- The future of the call is dropped between the down and the up event, for example by a
  `select!` or a time limit (`dc7af31`: "Release buttons and lift the touch when a future is
  cancelled").
- The outbox of the connection is full when the up event is queued (`8c73ffe`).
- A caller holds a key for an unknown time, for example until the user lets go, and forgets the
  up event, or `key(key, false)` goes over another protocol than the down event (`8c73ffe`).

## Decision

**Every press, hold and touch sends its release, also when the call fails or its future is
dropped.**

1. `press`, `hold`, `double_tap`, `swipe` and `tap` keep a guard while the key or finger is down.
   When the call ends early, the guard queues the release; a touch is lifted at the last point that
   was sent. Commit `dc7af31` adds the release for canceled futures (also the MRP hold guard),
   `333b930` the guard of the Companion `double_tap`, and `71e026d` the guard of the MRP press;
   `8c73ffe` says "press, hold and double_tap use this guard too".
2. A key held for an unknown time is a value: `AppleTv::key_down` returns a `KeyHold`, and
   `button_down` of each client returns a `ButtonHold`. Its `release` goes over the protocol of
   the press. A drop without `release` queues the release. It keeps a clone of the client, so
   the connection stays open while the key is held (`8c73ffe`).
3. Releases skip the outbox size limit (`71e026d`), so a full outbox cannot keep a key down
   (`docs/ARCHITECTURE.md` "Tasks"). The two up events that a Companion `double_tap` sends as
   `button` events do not skip it; only the release of its guard does.
4. No release is sent when the press was not sent (`Error::is_not_sent`). One exception: the
   guard of a Companion `double_tap` queues one up event whenever the call fails or its future
   is dropped, also when no down event was sent.
5. `AppleTv::key(key, down)` stays as a low-level call. Its up event does not skip the limit,
   and each event uses the protocol that is open at the time of the call.

The Siri hold follows the same rule; see the spec `siri-voice-input`.

Reason: written in `8c73ffe`: `key(key, down)` can leave a key held, because its up event does
not skip the outbox limit, can go over another protocol than the down event, and nothing sends
it when the caller forgets it. `dc7af31` records the same rule for canceled futures.

## Consequences

- A caller can cancel any press, hold, double tap, `key_down`, swipe or tap call without leaving
  input held on the device.
- The outbox can grow past 1 MiB by the size of the releases.
- A held key keeps its connection open; a caller that keeps a `KeyHold` keeps the connection.
- Over MRP, and for the screensaver key over Companion, `Ok` means only that the release was
  queued, because the device does not answer.
