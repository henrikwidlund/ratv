# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: touch-as-iphone-remote

## In-Force ADR Context Reviewed

The list in `docs/adr/README.md` was read, and the decision of each ADR that binds this change. Superseded and not in force: 0012, 0021, 0023, 0025, 0030; parts of 0004 and 0031. The ADRs that bind this change:

- docs/adr/0002-protocol-crates-are-sans-io.md - `TouchPhase` and `Touch` stay plain message types; the touch clock, the stroke rule and the waits are in `ratv`.
- docs/adr/0003-one-crate-per-protocol-layer.md - `TouchPhase` is a public item of `ratv-companion`, so its new names are named as breaking for that crate too.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv do not show these details; a real Apple TV still decides, so tasks.md has a device test before the commit.
- docs/adr/0007-one-background-task-per-connection.md - no new task; `swipe_direction` runs in the call, as `swipe`.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - no new socket call; `tap` has the time limit of `press`.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - `swipe_direction` and `tap` are Companion only, as `swipe`; the rustdoc table and the README get the new call.
- docs/adr/0015-errors-are-typed.md - no new error and no new `Argument` value; a distance or a coordinate out of range is limited, as touch coordinates are today.
- docs/adr/0018-scope-is-a-remote-control-with-a-display.md - touch stays one finger on the touch area of a remote; no game controller input.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - `tap`, `swipe_direction` and the changed `swipe` are tested on a device; a part that fails is not shipped.
- docs/adr/0027-strict-workspace-lints.md - no `unsafe` code, so `_ns` cannot be the time since boot without a new dependency (design.md D5).
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the timing tests of `swipe_direction` use a paused clock; the tests against the fake device wait with `WAIT_LIMIT`.
- docs/adr/0033-a-pressed-key-is-always-released-no-release-without-a-press.md - each stroke of `swipe_direction` is lifted by a guard, and no release is sent for a press that was not sent; `tap` has the release rules of `press`.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - a new allocation test measures a `touch` call; each measured call asserts that the device got its event.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it does not change or correct data from the device. It changes what ratv sends.
- docs/adr/0040-public-values-are-typed.md - `SwipeDirection` is a non-exhaustive enum; `TouchPhase` keeps its enum and mirrors the wire.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - `swipe_direction` is generic; nothing of one driver is in the library.
- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - stays in force for Siri; not touched.
- docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md - the rule that this change applies to touch. It asks to name each kept difference; see Notes.

Checked by title and not touched by this change: 0001, 0005, 0006, 0009, 0010, 0011, 0013, 0016, 0017, 0020, 0022, 0024, 0026, 0028, 0029, 0031, 0034, 0035, 0036, 0038, 0041, 0043, 0046 (MRP only). ADR 0005 and ADR 0006: the change reads nothing new from the device and changes no parser.

## Repository-Level ADRs Created

None. ADR 0045 already holds the decision; this change applies it to touch.

## Notes

- Kept differences that ADR 0045 asks to name: `swipe(from, to, duration)` stays (design.md D4); `_ns` is the time since the first use of the touch clock in the process, not the time since boot (design.md D5); the spelling `Canceled` for Apple's `Cancelled` (design.md D1); the 16 ms step of the moves, because the rate of the iPhone is not in the code (design.md, row 6).
- The maintainer decided on 2026-12-24: `tap()` without coordinates as a Select press, Apple's names for all five touch phases, the name `swipe_direction` with `SwipeDirection`, and the process clock for `_ns`.
