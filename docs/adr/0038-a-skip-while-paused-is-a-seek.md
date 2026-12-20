# ADR 0038 — A skip while paused is sent as a seek

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted                                               |
| **Supersedes** | — (none)                                               |
| **Date**       | 2026-12-20                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0020](0020-playback-follows-the-apps-command-list.md), [ADR 0023](0023-tvos-quirks-are-handled-only-with-device-evidence.md), `playback-control`, OpenSpec change `skip-while-paused-seeks` |

## Context

In the Apple TV app on tvOS 27.2.1, the first skip after a pause does nothing: the device answers,
but the position does not move. The MRP skip, the Companion skip and the Right key all act this way.
Skips that follow less than about 4 s apart show no new position while paused, so a held skip button
and fast taps seem to do nothing; at play, the video jumps by all of them. A seek always moves, also
as the first command, and ends this state. The device reports a seek up to about 1 s later. A seek
while playing pauses the video in the same app. Disney+ did not keep the position after a seek.

## Decision

**While the item is paused, `AppleTv::skip` sends a seek** to the position plus the seconds, at
least 0 and at most a known length. It does so only when the position is known, MRP is open, the
app lists the seek command and the app is not in `ClientOptions::skip_only_apps`. While playing,
it sends the skip.

**Skips that follow each other fast build on the last seek target,** for a short time, while the
reported position has not left the range of these seeks. Calls that can move the position, and
other events, end this; the `playback-control` spec lists them.

**The rule is on by default** and `ClientOptions::seek_skips_while_paused` turns it off.

Alternatives considered:

- **Leave it to the caller.** Rejected: each caller would need the same device knowledge and the
  same chain of seeks, and only `AppleTv` sees the merged state, the position and the command
  list together.
- **Send a seek to the same position before the skip.** Rejected: two commands per skip, and the
  seek target is known anyway.
- **Seek also while playing.** Rejected: it pauses the video in the Apple TV app.

## Consequences

**Positive**

- A skip while paused moves the position, also held or tapped fast.

**Negative / costs**

- The app sometimes starts playback after a skip or seek while paused. The plain skip does this
  too, so the library cannot avoid it.
- A position change with another remote within a few seconds of a skip can be overridden by the
  next skip, which builds on the last target.
- An app that acts differently after a seek while paused needs `skip_only_apps` or the option.
