# ADR 0033 — A pressed key is always released, and no release without a press

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted, supersedes ADR-0021                                       |
| **Supersedes** | [ADR 0021](0021-a-pressed-key-is-always-released.md)                |
| **Date**       | 2026-12-20                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0007](0007-one-background-task-per-connection.md), [ADR 0009](0009-connections-close-cleanly-within-one-second.md), `keys-and-touch`, `siri-voice-input`, [docs/ARCHITECTURE.md](../ARCHITECTURE.md) ("Tasks") |

## Context

ADR 0021 says that every press, hold and touch sends its release, and that no release is sent when
the press was not sent. It has one exception: the guard of a Companion `double_tap` queues an up
event whenever the call fails, also when no down event was sent. So a `double_tap` whose first
down event does not fit in the outbox still sends an up event, and the device gets a release
without a press. Releases skip the outbox limit, so this happens for example when the outbox is full.

## Decision

**Every press, hold and touch sends its release, also when the call fails or its future is
dropped. No release is sent when the press was not sent.**

1. `press`, `hold`, `double_tap`, `swipe` and `tap` keep a guard while the key or finger is down.
   When the call ends early, the guard queues the release; a touch is lifted at the last point that
   was sent.
2. A key held for an unknown time is a value: `AppleTv::key_down` returns a `KeyHold`, and
   `button_down` of each client returns a `ButtonHold`. Its `release` goes over the protocol of
   the press. A drop without `release` queues the release. It keeps a clone of the client, so
   the connection stays open while the key is held.
3. Releases skip the outbox size limit, so a full outbox cannot keep a key down. The two up events
   that a Companion `double_tap` sends as `button` events do not skip it; only the release of its
   guard does.
4. No release is sent when the press was not sent (`Error::is_not_sent`). This also holds for the
   guard of a Companion `double_tap`: it queues no up event when its first down event was not
   sent. When a later event fails or the future is dropped, it queues one up event. When the
   first down event timed out in the outbox, the events of the double tap that are queued after
   it are still sent; they end with an up event.
5. `AppleTv::key(key, down)` stays as a low-level call. Its up event does not skip the limit,
   and each event uses the protocol that is open at the time of the call.

The Siri hold follows the same rule; see the spec `siri-voice-input`.

Reason: the reasons of ADR 0021 stay. A release without a press tells the device about a key that
was never down, and the exception in ADR 0021 gave no reason for it.

## Consequences

- A caller can cancel any press, hold, double tap, `key_down`, swipe or tap call without leaving
  input held on the device.
- A failed call whose press was not sent sends nothing.
- The outbox can grow past 1 MiB by the size of the releases.
- A held key keeps its connection open; a caller that keeps a `KeyHold` keeps the connection.
- Over MRP, and for the screensaver key over Companion, `Ok` means only that the release was
  queued, because the device does not answer.
