# ADR 0018 — The scope is a remote control with a display

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0003](0003-one-crate-per-protocol-layer.md), [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), [ADR 0020](0020-playback-follows-the-apps-command-list.md), `volume-and-outputs`, [change](../../openspec/changes/archive/2026-12-19-remote-control/), [crates/ratv/README.md](../../crates/ratv/README.md) ("What it does", "Not supported"), [crates/ratv-mrp/proto](../../crates/ratv-mrp/proto) |

## Context

The Apple TV protocols (Companion, MRP) have more messages than a remote control needs. The
protocols have messages for AirPods listening modes, game controller input, multi-room audio and
handoff, commands to play a given movie, show or song, the Top Shelf items of the app in focus,
the Up Next list of the Apple TV app, and commands that come from iPod-era players. The `.proto`
files in `crates/ratv-mrp/proto` show some of them, for example `SetListeningModeMessage` and
`GameControllerMessage`. The README section "Not supported" (`crates/ratv/README.md`) says that
the iPhone remote can read the Up Next list and the Top Shelf items and play a given movie, show
or song over Companion.

Each feature that the library offers needs to be specified, tested on a device and kept working
across tvOS versions. A maintainer has to choose what the library is for.

## Decision

**ratv covers what a remote control with a display needs**: keys and touch, power, apps and
accounts, text input, playback, now playing with artwork, volume and output devices, and Siri
voice input. Features outside that use are not part of the library:

- AirPods modes, game controller input, multi-room audio beyond the speaker group of the Apple TV
  itself (see `volume-and-outputs`), and handoff.
- Playing a given movie, show or song.
- The Top Shelf items of the app in focus.
- The Up Next list of the Apple TV app (read it, add and remove items, mark items as watched).
  This list is not the play queue in `NowPlaying::up_next`, which is in scope.
- Commands of iPod-era players.

The README section "Not supported" (`crates/ratv/README.md`) lists only three of these items:
the Up Next list, the Top Shelf items and playing a given movie, show or song. The other items
are written down here for the first time.

Reason: this is a decision of the maintainer.

Reason for some items (maintainer choices of 2026-11-09): playing given content is of no use without
media browsing. The device shows Top Shelf items only for the app in focus. The Up Next list of the
Apple TV app has no use case for a remote.

Reason (reconstructed): without media browsing, a caller has no name for the content.

## Consequences

- A request for one of the excluded features is a change of scope. It needs a new ADR that
  supersedes this one.
- The protocol crates can still decode messages that the library does not use: they are generic
  and stay public (ADR 0003).
- `crates/ratv/README.md` "Not supported" stays the user-facing list. It does not name all
  items of this ADR.
