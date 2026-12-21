# ADR 0039 — tvOS quirks are handled only with device evidence, public reports included

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted, supersedes ADR-0023 and part of ADR-0004     |
| **Supersedes** | [ADR 0023](0023-tvos-quirks-are-handled-only-with-device-evidence.md); [ADR 0004](0004-bunatv-first-pyatv-second-the-device-decides.md), only the device-test consequence and, for a report-only quirk, the rule that a real device decides |
| **Date**       | 2026-12-21                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0004](0004-bunatv-first-pyatv-second-the-device-decides.md), [ADR 0005](0005-data-from-the-device-is-untrusted-and-bounded.md), [ADR 0016](0016-siri-uses-companion-first.md), `mrp-now-playing`, `merged-now-playing`, `siri-voice-input`, [change](../../openspec/changes/archive/2026-12-19-now-playing/), `0163a96`, `3c5b05d`, `b3537ec`, `0df8f2f`, `660062a`, `61fbc1f`, `fdf9c69`, `8312055` |

## Context

The data that tvOS sends does not always match what the protocol suggests. Each tvOS version
can change it. Some examples that a real device showed, and that the library handles:

- The Apple TV app on tvOS 27.2 sends state Playing for a playing video while the item rate
  stays 0 (`0163a96`).
- The Apple TV app on tvOS 27.2 reports automatic subtitles as current but does not list them,
  and refuses them in a command (`3c5b05d`).
- A new MRP connection gets the device state some time after the connect, so the first now
  playing value must wait for it (`0df8f2f`, tvOS 27.2.1).
- The device can send a Siri endpoint of an earlier session after a new session started
  (`660062a`).
- After Home, MRP can keep or switch to an app that plays nothing (`61fbc1f`, `fdf9c69`,
  `8312055`).

ADR 0023 listed `b3537ec` with these. That quirk did not come from the test device: pyatv issue
#2953 reports that tvOS 27.2 does not always send the message that names the now playing app,
seen by pyatv users with Netflix. The test device has not shown it: there the apps that were
checked send the message, and Netflix was not checked. The maintainer chose to add the fallback
with tests and to check on the device later (2026-11-27), and then to keep it as a known item, not
as open work, because the fallback covers both cases (2026-11-28).

## Decision

The library changes or corrects data from the device only to handle a quirk that device evidence
shows. Device evidence is one of:

- data from a real device: from a maintainer's test device, or logs or captures that a user sent,
  also in a report or an issue;
- a public report without logs or captures (for example a pyatv issue or a ratv issue) that names
  the tvOS version and what the device did.

An edge case that comes only from reading the code, with no device evidence, is not handled.

A report-only quirk is a quirk known only from a public report, or from logs or captures of a user
when no device that shows the quirk can be tested. It is handled only with a small fallback that
cannot make the result worse on a device that does not show the quirk. The device test is optional,
and the pull request names the report or the logs instead.

Except for a report-only quirk, a quirk known from data from a real device is tested on a real Apple
TV that shows it, a maintainer's device or the user's, before it is handled. The pull request names
that model and tvOS version.

For every quirk, the commit or the code comment names the report or the tvOS version where the
quirk was seen, when it is known.

This does not cover safety: data from the device is always bounded and never makes the library
panic or hang (ADR 0005). Values that are not finite are always dropped.

Reason: this is a decision of the maintainer (2026-12-08: "fix if we have proof it has happened,
otherwise list as considered and rejected as edge case"). A rule for a case that no device has shown
adds code, tests and review rounds (a choice of 2026-12-09), and it can be wrong for the real device
(a choice of 2026-12-04 rejected a proposed rule that would misread a real 8-byte message). The
maintainer chose on 2026-12-20 that a public report from real devices counts, when the fix is a
small fallback that cannot hurt.

Reason for user logs and ratv issues: on 2026-12-21 the maintainer added them as device evidence
(the Siri change of [ADR 0016](0016-siri-uses-companion-first.md) came from a user report). The
same day the maintainer chose three more points. The test runs on any real Apple TV that shows the
quirk, also the user's. A report with logs or captures counts as data from a real device. Such a
report is handled like a public report when no device that shows the quirk can be tested.

Reason (reconstructed) for code-only edge cases, also: a rule for a case that no device has shown
can add behavior that callers must understand.

Alternatives considered:

- **Only data from the test device counts.** Rejected: on 2026-12-20 the maintainer chose to count
  public reports, over listing `b3537ec` as the one exception in ADR 0023. Rejected (reconstructed),
  also: a known tvOS fault that the test device does not show would stay open.

## Consequences

- Each quirk rule has a test, and names the tvOS version or the report where it was seen when
  that is known, so it can be checked again on a later tvOS.
- Some code paths keep their plain behavior even where a code reader sees a possible problem.
- A new quirk needs data from a real device, or a public report of the quirk, before it is
  fixed.
- A report-only quirk does not wait for a test on a real device, and such a test is not open
  work.
- Any change that alters how the library talks to the device, a quirk fix included, is tested on
  a real Apple TV, except a fix for a report-only quirk. The contributor can run the test in any
  way, but must run it and check the results. The pull request names the model and tvOS version
  (CONTRIBUTING.md).
