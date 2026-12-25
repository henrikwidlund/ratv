# ADR 0046 — MRP follows `mediaremoted` of iOS

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-24                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0004](0004-bunatv-first-pyatv-second-the-device-decides.md), [ADR 0013](0013-mrp-code-is-generated-and-committed.md), [ADR 0018](0018-scope-is-a-remote-control-with-a-display.md), [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), [ADR 0029](0029-ship-the-bunatv-license-with-ratv-mrp.md), [ADR 0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md), [ADR 0044](0044-companion-siri-follows-the-iphone-remote.md), [ADR 0045](0045-the-companion-connection-follows-the-iphone-remote.md), `mrp-connection`, `playback-control`, `mrp-now-playing`, `volume-and-outputs`, change `mrp-as-ios` |

## Context

[ADR 0045](0045-the-companion-connection-follows-the-iphone-remote.md) decided that the
Companion connection sends what the iPhone remote sends. It does not cover MRP.

The buttons of the iPhone remote do not use MRP. On iOS, the MRP client is the daemon
`mediaremoted`: it connects to an Apple TV. Assumed, not read: it does so for Control Center,
the lock screen and other system parts. On 2026-12-24 its code was read (iOS 27.3.1:
`mediaremoted` and the frameworks MediaRemote, MediaPlaybackCore and MediaPlayer) and compared
with ratv. Some values are not made in `mediaremoted`: the app that calls MediaRemote builds
them, and the daemon forwards them. ratv names itself as the TV Remote app, with values that
come from older open source clients. The read found differences in the device info, in the
header of each message, in the options of a command, in the queue request, in the volume
messages and in the close.

The Apple TV is built and tested against `mediaremoted`. A client that names itself in another
way, or that sends another form of a message, can stop working with any tvOS update.

The read also showed that iOS 27.3.1 has no sender for some MRP messages that ratv sends and
that the Apple TV still takes, for example voice input.

## Decision

**Over MRP, ratv sends what `mediaremoted` of iOS sends: the same values in the device info, the
same header fields, the same options and the same request forms, as far as the iOS code shows
it.** The rules of ADR 0044 and ADR 0045 hold here too:

- A difference that the iOS code shows is removed, also when no device shows a fault from it.
- The iOS code is a source next to bunatv, pyatv and device tests (ADR 0004). A real Apple TV
  still decides: each such change is tested on a real device, and a part that fails there is not
  shipped (ADR 0019).
- The maintainer can keep a difference for a stated reason. The change that keeps it names the
  difference and the reason.
- A value that the code read does not show stays as it is. ratv does not guess a value of iOS.
  A field with a part that is not known is not sent. The change names each such value.
- When the read shows a value but only assumes the code path that leads to it, the change says
  "assumed" and builds that part so that it can be dropped alone.
- This is not a quirk rule of ADR 0039: it does not change or correct data from the device. It
  changes what ratv sends.

Two more rules:

- **A message that only ratv sends stays while a feature of the library needs it.** Examples are
  MRP voice input, `GET_KEYBOARD_SESSION` and `GET_VOLUME_MUTED`. When such a message and a
  value of iOS cannot work together on a real device, the message stays and the value of iOS is
  not used.
- **This ADR adds no feature.** A message that iOS sends for a feature that ratv does not have
  is not sent. What the library offers is decided by its scope (ADR 0018).

A field that the read adds to a message is added to the `.proto` files by hand, with a comment
(ADR 0013). The license file of ADR 0029 stays as it is.

Reason: a decision of the maintainer (2026-12-24: mimic the differences of the device info, the
header, the command options, the queue request, the volume messages and the close; check them
on a real device as the last step; keep each message that only ratv sends; send a field only
when its value is known from the code). The maintainer wants the same rule for MRP as for
Companion.

## Consequences

- ratv names itself to the Apple TV as `mediaremoted`, not as the TV Remote app. The device can
  treat the client in another way than before; the device test of the change checks this.
- Each MRP message is a little longer, because it carries a unique identifier.
- The source of each detail is a code read of one iOS version. The change that uses it names the
  iOS version and build, the evidence for each row, and what was not read.
- The read covered iOS only. What tvOS does with each field is known only from device tests.
- When a later iOS version changes a value or a form, ratv follows only after a new read and a
  device test.
