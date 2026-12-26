# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: captions-toggle

## In-Force ADR Context Reviewed

The ADRs that bind this change:

- docs/adr/0002-protocol-crates-are-sans-io.md - the new message, the new command and the source version reader do no I/O; the choice of the form and the wait are in `ratv`.
- docs/adr/0003-one-crate-per-protocol-layer.md - the public items of `ratv-companion` are library API, so the new variant of `MediaControl` is named as breaking for that crate.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv do not show these messages; a real Apple TV decides, so tasks.md has a device test before the library code and one as the last task.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - `_sv` is read without a copy from a message inside the frame limit; a value that cannot be read gives the captions request and no error.
- docs/adr/0006-parsers-are-fuzzed.md - the new public reader `has_toggle_captions` is called from the `companion` fuzz target.
- docs/adr/0007-one-background-task-per-connection.md - no new task; the call does not write the now playing value, which the task owns (design.md D7).
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - the request has the limit `ClientOptions::timeout`, as every Companion request.
- docs/adr/0010-the-caller-owns-reconnects.md - the form belongs to one connection and is read again by a new connect.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - `toggle_captions` is Companion only; the rustdoc table and the README get the new call.
- docs/adr/0015-errors-are-typed.md - the unknown caption state is a new typed variant, `Error::CaptionsUnknown`; no silent `Ok`.
- docs/adr/0018-scope-is-a-remote-control-with-a-display.md - the captions button is a button of a remote control and belongs to playback, which is in scope. The features that stay out (Up Next, Top Shelf, playing a given item) are not touched.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - a form that fails in the device test is not shipped; tasks.md stops then and the artifacts are updated first. Command 13 had no effect on tvOS 27.3, a device that the iPhone does not send it to; the maintainer decided on 2026-12-26 to ship it for older devices as not tested (design.md D4).
- docs/adr/0020-playback-follows-the-apps-command-list.md - not touched; the captions toggle does not use the MRP command list.
- docs/adr/0022-now-playing-is-mrp-with-companion-merged.md - the merged value still takes `captions_enabled` from Companion; the call reads the Companion value itself.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - `captions_enabled` stays what the device sent; the call does not write a guessed value (design.md D7).
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the test of the missing answer uses a paused clock or marks its own limit.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the new messages hold no personal data; no new log line shows message content.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - no hot path is touched, so no allocation test changes (design.md, "Hot paths").
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it does not change or correct data from the device. The choice by source version is what the iPhone remote does.
- docs/adr/0040-public-values-are-typed.md - `CaptionSetting` is an enum; `ToggleCaptions` holds a `bool` and writes the string of the wire.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - the call is generic; nothing of one driver is in the library.
- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - not touched.
- docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md - the messages, keys and value types are those of the iPhone remote, with the older form for older devices. The ADR adds no feature by itself: the maintainer chose this feature on 2026-12-24. The maintainer decided on 2026-12-24 to keep two differences; design.md D6 and D7 name them with their reasons.

Not touched by this change: 0001, 0009, 0011, 0013, 0016, 0017, 0026, 0027, 0028, 0029, 0031, 0033, 0034, 0035, 0038, 0041, 0043, 0046. Superseded and not in force: 0012, 0021, 0023, 0025, 0030; parts of 0004 and 0031.

## Repository-Level ADRs Created

None.

## Notes

- No new ADR is needed. ADR 0018 already has playback in scope, and ADR 0045 already decides the form: what the iPhone remote sends, with the older form for older devices.
- The two kept differences (design.md D6 and D7) are decisions for this change only. They make no lasting rule, so they need no ADR.
