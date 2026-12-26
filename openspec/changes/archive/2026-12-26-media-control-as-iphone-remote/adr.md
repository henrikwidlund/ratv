# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: media-control-as-iphone-remote

## In-Force ADR Context Reviewed

All files in `docs/adr/` were read. Superseded and not in force: 0012, 0021, 0023, 0025, 0030; parts of 0004 and 0031. The ADRs that bind this change:

- docs/adr/0002-protocol-crates-are-sans-io.md - the new message types and the new reader do no I/O; the choice of the form, the kept transaction id and the waits are in `ratv`.
- docs/adr/0003-one-crate-per-protocol-layer.md - the public items of `ratv-companion` are library API, so the new items and the behavior change of `Event::parse` are named for that crate.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv use the legacy form only; the iOS code is the source here, and a real Apple TV still decides, so the change ends with a device check.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - the fetch answer and the status event are read from one frame with the frame limit of today; the reader takes one integer; an answer without flags changes no state.
- docs/adr/0006-parsers-are-fuzzed.md - the `companion` fuzz target calls `media_control_status`, and it already calls `Event::parse` and `volume_response`, which change.
- docs/adr/0007-one-background-task-per-connection.md - no new task; the task of the connection reads the answer to `FetchMediaControlStatus`.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - the fetch of the connect has the connect step limit; the fetch of `refresh` has no waiting call and so no wait; no new socket call.
- docs/adr/0009-connections-close-cleanly-within-one-second.md - the close removes one more registration in the legacy form only; its limits do not change.
- docs/adr/0010-the-caller-owns-reconnects.md - the media control form belongs to one connection and is set again by each connect.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - the protocol of each call does not change; only the form of the Companion message does.
- docs/adr/0015-errors-are-typed.md - no new `Error` variant and no new `Argument` value; the fallback at connect acts on any error answer to the fetch.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - the device check is the last step before the commit; design.md, "Device check", says for each result what is shipped and what is not.
- docs/adr/0020-playback-follows-the-apps-command-list.md - the routing does not change; "the Companion media control" in the ADR is the form in use, the status form or the legacy form.
- docs/adr/0022-now-playing-is-mrp-with-companion-merged.md - the now playing fetch of `refresh` and its place in the connect do not change.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - `media_controls` and `Event::MediaControl` still report what the device sent; no display rule.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the tests of the no-answer and late-answer cases use a paused clock or mark their own limit.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the flags and the volume are not personal data; no new log line carries text input or account data.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - `dispatch_allocations` gets a `MediaControlStatus` event and asserts that the stored flags change to another value.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it does not correct data from the device. The one fallback is the one that the iPhone remote has.
- docs/adr/0040-public-values-are-typed.md - the command stays the `MediaControl` enum and the flags stay `MediaControlFlags`; the message structs mirror the wire.
- docs/adr/0041-relative-volume-and-fades-wait-for-a-device-test.md - not touched; `volume` and `set_volume` keep their meaning and only change the message name.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - nothing of one driver is in the library.
- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - stays in force for Siri; not touched.
- docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md - the decision that this change follows: the status form as the iPhone remote sends it, the legacy form as the fallback that the iPhone remote has, no message removed (the volume commands stay), and a part that fails on the device is not shipped.

Read and not touched by this change: 0001, 0011, 0013, 0016, 0017, 0018, 0026, 0027, 0028, 0029, 0031, 0033, 0034, 0035, 0038, 0043.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change. ADR 0045 holds the decision.

## Notes

- ADR 0045 is not edited by this change.
- Kept differences that ADR 0045 asks to name: ratv sends the volume commands 5 and 6, which the iPhone remote never sends (design.md D2); a `FetchMediaControlStatus` without an answer at the connect step limit gives the legacy form, where the iPhone waits for the limit of its own request (design.md D1); the registration of `MediaControlStatus` is sent without the options that the iPhone passes, because their wire form was not read (design.md, "The differences").
- The result of the device check can add a kept difference (design.md, "Device check"). The maintainer then decides whether a new ADR is needed.
