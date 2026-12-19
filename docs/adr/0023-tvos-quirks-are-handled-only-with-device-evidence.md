# ADR 0023 — tvOS quirks are handled only with device evidence

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted                                               |
| **Supersedes** | — (none)                                               |
| **Date**       | 2026-12-19                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0004](0004-bunatv-first-pyatv-second-the-device-decides.md), [ADR 0005](0005-data-from-the-device-is-untrusted-and-bounded.md), `mrp-now-playing`, `merged-now-playing`, `siri-voice-input`, [change](../../openspec/changes/archive/2026-12-19-now-playing/), `0163a96`, `3c5b05d`, `b3537ec`, `0df8f2f`, `660062a`, `61fbc1f`, `fdf9c69`, `8312055` |

## Context

The data that tvOS sends does not always match what the protocol suggests. Each tvOS version
can change it. Some examples that a real device showed, and that the library handles:

- The Apple TV app on tvOS 27.2 sends state Playing for a playing video while the item rate
  stays 0 (`0163a96`).
- The Apple TV app on tvOS 27.2 reports automatic subtitles as current but does not list them,
  and refuses them in a command (`3c5b05d`).
- tvOS 27.2 does not always send the message that names the now playing app (`b3537ec`).
- A new MRP connection gets the device state some time after the connect, so the first now
  playing value must wait for it (`0df8f2f`, tvOS 27.2.1).
- The device can send a Siri endpoint of an earlier session after a new session started
  (`660062a`).
- After Home, MRP can keep or switch to an app that plays nothing (`61fbc1f`, `fdf9c69`,
  `8312055`).

## Decision

The library changes or corrects data from the device only to handle a quirk that data from a
real device shows. The commit or the code comment names the tvOS version where it was
seen, when it is known. An edge case that comes only from reading the code, with no device
data, is not handled.

This does not cover safety: data from the device is always bounded and never makes the library
panic or hang (ADR 0005). Values that are not finite are always dropped.

Reason: this is a decision of the maintainer.

Reason (reconstructed): reading the code can suggest edge cases that no device has shown. A rule
for such a case adds code, tests and behavior that callers must understand, and it can be wrong
for the real device or cover a case that never happens.

## Consequences

- Each quirk rule has a test, and names the tvOS version where it was seen when that is known,
  so it can be checked again on a later tvOS.
- Some code paths keep their plain behavior even where a code reader sees a possible problem.
- A new quirk needs data from a real device before it is fixed.
