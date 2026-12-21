# ADR 0024 — The library reports facts; hosts own their display policy

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted                                               |
| **Supersedes** | — (none)                                               |
| **Date**       | 2026-12-19                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0022](0022-now-playing-is-mrp-with-companion-merged.md), [ADR 0023](0023-tvos-quirks-are-handled-only-with-device-evidence.md), `merged-now-playing`, [change](../../openspec/changes/archive/2026-12-19-now-playing/), `61fbc1f`, `fdf9c69`, `0df8f2f`, `8312055`, `af64a2b` |

## Context

A host, for example a driver for a remote control with a display, shows what plays. It must
decide when to clear the display, for example after the user goes to the Home Screen. The device
sends no signal for the Home Screen (from maintainer device tests with no public record). After
Home, MRP can keep an app that plays nothing, or name an older app, and keep parts of its last
item (`61fbc1f`, `8312055`).

An earlier version cleared only the app, state, rate, position and duration in that case
(`61fbc1f`). The value then still had the artist, album, artwork id and command list of the old
item. Later the same day, `fdf9c69` replaced this with an empty value.

A host also needs to know when the value holds data from the device. Without that, an empty
value can mean "nothing plays" or "no data yet". In `0df8f2f`, a host that trusted the known
flag cleared its display and filled it again, because the flag was true while the value was
still empty for 20 to 65 ms.

## Decision

The library gives one normalized value and the facts a host needs to use it:

- With both protocols, the value is empty (`NowPlaying::default()`) when MRP has no title and
  Companion says nothing plays, unless MRP names a new app after that and that app plays.
- `now_playing_known` says when the value holds data from the device, so an empty known value
  means that nothing plays. `wait_now_playing_known` waits for it with a limit.

Display rules stay in the host: how long to wait before a clear, what to show while nothing
plays, and how to animate changes. The library does not add delays, display states or helpers
for one host's display.

Reason: the empty value is recorded in `fdf9c69`. The known flag came in `af64a2b`; `0df8f2f`
records when it is true. `fdf9c69` empties the value "so a host needs no rule for a value with no
state but old item data".

Reason for keeping display rules out of the library: ratv stays a generic library, with no API
shaped for one host. The maintainer (2026-11-28): "the ratv lib should not have specific apis to
fit the need of this driver". The same choice was made for one more display rule on 2026-12-03
("Host policy. ratv stays generic.").

## Consequences

- The library must make the value and the flag correct, also at connect and after Home, so that
  a host can trust them (`0df8f2f`, `8312055`).
- A host that wants a delay or a fade writes it itself.
- A request from a host for a display rule is answered with a fact in the value or a flag, or
  not at all.
