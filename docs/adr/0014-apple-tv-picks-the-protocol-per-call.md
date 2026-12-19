# ADR 0014 — `AppleTv` picks the protocol for each call from a fixed table

|                |                                                                                  |
| -------------- | -------------------------------------------------------------------------------- |
| **Status**     | Accepted                                                                         |
| **Supersedes** | — (none)                                                                         |
| **Date**       | 2026-12-19                                                                       |
| **Deciders**   | `@henrikwidlund`                                                                 |
| **Related**    | [ADR 0016](0016-siri-uses-companion-first.md), [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), [ADR 0020](0020-playback-follows-the-apps-command-list.md), `apple-tv-handle`, `keys-and-touch`, `playback-control`, `siri-voice-input`, [change](../../openspec/changes/archive/2026-12-19-apple-tv-handle-and-siri/), `42ed0d8`, `09b0585`, `dc7af31`, `333b930` |

## Context

An Apple TV offers two protocols for remote control: Companion, which the iPhone remote uses, and
MRP over AirPlay 2. Many calls exist on both, for example keys, play and pause, volume and Siri.
Some exist on one only: power, apps, text input and touch on Companion; seek, languages, chapters,
the play queue and artwork on MRP. Either connection can fail to connect or close on its own.

`AppleTv` has one call for each action, and each call must pick a protocol.

## Decision

**Each `AppleTv` call uses a fixed protocol, or a fixed pair "A, else B".** The rustdoc of
`AppleTv` and the README have a short form of this table (`crates/ratv/src/apple_tv.rs`,
`09b0585`):

| Feature | Protocol |
|---|---|
| buttons | Companion, else MRP |
| play, pause, play/pause, next, previous, skip, fast forward, rewind | MRP, else Companion |
| stop | MRP |
| seek, shuffle, repeat, speed, rating, like, languages, chapters, queue, artwork, volume state, mute | MRP |
| now playing | MRP, with Companion merged in, else the one protocol of the handle |
| volume | MRP, else Companion |
| power, apps, accounts, text input, swipe, tap | Companion |
| Siri | Companion, else MRP |

The protocol of each call is in `apple-tv-handle`. The details of the playback rows, where a call
can leave its protocol, are in `playback-control`, of the buttons in `keys-and-touch`.

**"A, else B" uses an open connection first.** A is used when it is open; B when A is not open
and B is. When both are open, or both are closed, A is used, and a closed client fails with
`Error::Closed`. A call that needs a protocol the handle has no client for fails with
`Error::NotConnected` and that protocol.

Reason (reconstructed) for "open connection first": a call should keep working when one protocol
has closed and the other can do it. Commit `dc7af31` made this change ("Use an open connection
first when both protocols support a command") but gives no reason.

The order of each row:

- Siri: see [ADR 0016](0016-siri-uses-companion-first.md).
- Reason (reconstructed) for the playback rows: MRP has the command list of the app (see
  [ADR 0020](0020-playback-follows-the-apps-command-list.md)). MRP first is in the code since
  `42ed0d8`, and routing by the command list came in `333b930`; no commit gives a reason.
- Reason (reconstructed) for buttons: Companion is the protocol of the iPhone remote, and the
  device answers each Companion button request except for `Key::Screensaver`, while it does not
  answer MRP button events. A caller can then see a failed press. This is the most likely reason,
  based on the rustdoc of `press`, `hold` and `key_down` ("Over MRP, and for
  [`Key::Screensaver`], the device does not answer").
- Reason (reconstructed) for volume: MRP reports the volume and whether it can change, so the
  protocol that reports the state also sets it. No commit or doc gives a reason.
- Reason (reconstructed) for the one-protocol rows: the other protocol has no such message, or
  none that works on a device (for MRP touch, see
  [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md)). This is the most likely
  reason, based on the README lists of what each protocol gives.

## Consequences

- A caller uses one handle and does not choose a protocol. When one protocol closes, calls that
  the other supports keep working.
- A caller that wants a given protocol uses the client from `AppleTv::companion()` or
  `AppleTv::mrp()`.
- A new call on `AppleTv` needs a row in the table of the rustdoc and of the README, and its
  protocol in `apple-tv-handle`.
- A changed row changes behavior for callers and needs a new ADR or a spec change.
