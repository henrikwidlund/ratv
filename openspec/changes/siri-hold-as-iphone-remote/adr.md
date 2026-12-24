# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: siri-hold-as-iphone-remote

## In-Force ADR Context Reviewed

- docs/adr/0002-protocol-crates-are-sans-io.md - the new messages (`HidClick`, `FetchSiriStatus`, the `SiriAudio` level) and `Encoder::float32` do no I/O; the order and the waits are in `ratv`.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv do not show these details; a real Apple TV still decides, so tasks.md has a device test before the merge.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - the `FetchSiriStatus` answer goes through the bounded reader of `_siriInfo`; an answer that cannot be read changes nothing.
- docs/adr/0006-parsers-are-fuzzed.md - the new public reader for the `FetchSiriStatus` answer is called from the `companion` fuzz target.
- docs/adr/0007-one-background-task-per-connection.md - no new task; the pending `_siriStart` answer is a receiver that `Siri` reads.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - the pending start answer has the limit `ClientOptions::timeout`.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - `AppleTv::start_siri` keeps its order; `SiriAsleep` over Companion does not fall back to MRP, as `SiriDisabled`.
- docs/adr/0015-errors-are-typed.md - the asleep case is a new typed variant, `Error::SiriAsleep`.
- docs/adr/0016-siri-uses-companion-first.md - Companion stays first; this change makes the Companion path closer to the iPhone remote, which that ADR names as the model.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - a part that fails in the device test (for example the `_hBtS` 0 click) is removed before the merge.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the tests that wait for a time limit (no answer to `_siriStart` or `FetchSiriStatus`) mark their own limit as CONTRIBUTING.md asks.
- docs/adr/0033-a-pressed-key-is-always-released-no-release-without-a-press.md - the Siri key is held with a `ButtonHold`, so each exit path releases it, and no release is sent when the press was not sent.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - no new log line shows message content; the `FetchSiriStatus` answer shows only in the message log with `sensitive-logs`; audio and levels are not logged.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - the level is measured without an allocation; the allocation tests of the Siri send stay and check the effect.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it does not correct data from the device. The user report is named in the pull request. ADR 0044 says how a code read of iOS counts.
- docs/adr/0040-public-values-are-typed.md - `HidClick` is its own message type; `ButtonState` gets no raw value.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - `set_gain` takes a plain level; nothing of one driver or remote is in the library.

## Repository-Level ADRs Created

- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - for Siri over Companion, ratv sends what the iPhone remote sends, as read from the iOS code; a real device still decides.

## Notes

- Open Question 1 of design.md (`_siriEndpoint`) waits for the maintainer. It is not part of the tasks.
