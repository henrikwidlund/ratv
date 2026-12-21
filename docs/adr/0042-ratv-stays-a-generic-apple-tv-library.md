# ADR 0042 — ratv stays a generic Apple TV library

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted                                               |
| **Supersedes** | — (none)                                               |
| **Date**       | 2026-12-21                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0018](0018-scope-is-a-remote-control-with-a-display.md), [ADR 0024](0024-the-library-reports-facts-hosts-own-display-policy.md), [ADR 0038](0038-a-skip-while-paused-is-a-seek.md) |

## Context

The first host of ratv is a driver for a remote control with a display. Some needs of that driver
are rules of one host, for example how it works around a quirk of its own platform. Other needs are
device behavior that every user of ratv meets, for example that a skip while paused must be sent as
a seek, or that the play/pause toggle (`play_pause`) must also wake the Apple TV from the
screensaver.

## Decision

- ratv has no API that is shaped for one host. A rule that only one host needs stays in that
  host.
- Device behavior that every user of ratv meets goes into ratv, so that each user gets the fix
  and no host keeps its own copy.
- When it is not clear where a rule belongs, the maintainers of ratv and of the host decide it
  together.

Reason: the maintainer (2026-11-28, for the Apple TV driver): "the ratv lib should not have specific
apis to fit the need of this driver, for example, ratv should not have logic to take care of the
systemd quirk", and the two sides should "find out what makes sense from both repos perspective".
Fixes that moved into ratv, so that all ratv users get them: the screensaver wake of `play_pause` (a
choice of 2026-12-02: "Lib keeps last AttentionState"), and a skip while paused sent as a seek (a
choice of 2026-12-20: "Pro: all ratv users", [ADR 0038](0038-a-skip-while-paused-is-a-seek.md)).

## Consequences

- A request from a host for a new API is checked first: is it device behavior, or a rule of that
  host? A rule of one host stays in that host.
- Display rules stay in the host ([ADR 0024](0024-the-library-reports-facts-hosts-own-display-policy.md)).
- A fix that moves from a host into ratv is removed from the host after the host updates ratv.
