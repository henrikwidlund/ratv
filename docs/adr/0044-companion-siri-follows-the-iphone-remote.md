# ADR 0044 — Companion Siri follows the iPhone remote, as read from the iOS code

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-23                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0004](0004-bunatv-first-pyatv-second-the-device-decides.md), [ADR 0016](0016-siri-uses-companion-first.md), [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), [ADR 0033](0033-a-pressed-key-is-always-released-no-release-without-a-press.md), [ADR 0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md), `siri-voice-input`, change `siri-hold-as-iphone-remote` |

## Context

Siri over Companion was built from bunatv and pyatv (ADR 0004) and from tests on a real Apple TV.
It works on the tvOS versions that were tested (ADR 0016).

On 2026-12-23 a user reported that with the "Siri AI" setting on (US region, tvOS 27.3 and
27.3.1), a Siri hold with a text field in focus opens Siri and does not dictate, while the iPhone
remote dictates. No device of a maintainer has this setting.

To find the difference, the code of the iPhone remote in iOS 27.3.1 (TVRemoteUI, TVRemoteCore,
Rapport) was read and compared with what ratv sends. The iPhone sends more than ratv does: it
holds the Siri key around the Siri session, it does not wait for the answer to the start, and it
sends the level of the microphone. The open libraries do not show these details.

## Decision

**For Siri over Companion, ratv sends what the iPhone remote sends, in the same order and with the
same value types, as far as the iOS code shows it.** The iOS code is a source for this, next to
bunatv, pyatv and device tests. This ADR does not change ADR 0004: bunatv and pyatv are still read
first, and they do not have these details. When the iOS code and a library differ, ratv follows
the iOS code if the test on a real device passes. If that test fails, the part is not shipped
(ADR 0019).

- A difference that the iOS code shows is removed, also when no device shows a fault from it.
- A part that the iOS code turns off on the iPhone (for example the push-to-talk fields) stays
  off by default in ratv.
- The maintainer can keep a difference for a stated reason, for example a result of a device
  test. The change that keeps it names the difference and the reason.
- A real Apple TV still decides (ADR 0004): every such change is tested on a real device, and a
  part that fails there is not shipped (ADR 0019).
- This is not a quirk rule of ADR 0039: it does not change or correct data from the device. It
  changes what ratv sends.

Reason: a decision of the maintainer (2026-12-23: copy the iPhone for protocol correctness, every
difference, not only the ones that could explain the report). The Apple TV is built and tested
against the iPhone remote, so the sequence of the iPhone is the one most likely to keep working
on new tvOS versions.

## Consequences

- A Siri hold sends more messages: the Siri key press and release around the session.
- A start error can come after `start_siri` returned.
- The source of a detail is a code read of one iOS version. The change that uses it names the
  iOS version and build, and what was not read.
- When a later iOS version changes the sequence, ratv follows only after a new read and a device
  test.
