# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: companion-session-as-iphone-remote

## In-Force ADR Context Reviewed

The index in `docs/adr/README.md` was read. Superseded and not in force: 0012, 0021, 0023, 0025, 0030; parts of 0004 and 0031. The ADRs that bind this change:

- docs/adr/0002-protocol-crates-are-sans-io.md - the new and changed messages and `touch_start_response` do no I/O and read no clock; the order, the waits and the counters are in `ratv`.
- docs/adr/0003-one-crate-per-protocol-layer.md - the public items of `ratv-companion` are library API, so `NoHandlerReply` and the new field of `TouchStop` are named as breaking for that crate.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv do not show these details; a real Apple TV still decides, so tasks.md has a device test before the commit.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - a request of the device that the library does not know gets one small answer, which is dropped when the outbox is full; a `_touchStart` answer without a usable `_i` gives no touch id.
- docs/adr/0006-parsers-are-fuzzed.md - the new reader `touch_start_response` is called from the `companion` fuzz target.
- docs/adr/0007-one-background-task-per-connection.md - no new task; the task answers the unknown requests, as it answers `_siriEndpoint` today.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - the connect and the close each have one deadline; no new socket call.
- docs/adr/0009-connections-close-cleanly-within-one-second.md - the close sends more messages before `_sessionStop`; the waits for answers stay within `timeout`, the drop of the last clone does not wait, and the clean close and its 1 s limit do not change. The ADR says "Companion sends the session stop"; that still holds, so it is not superseded.
- docs/adr/0010-the-caller-owns-reconnects.md - the touch id, the text session state and the transaction counter belong to one connection and start again with a new connect; the session counter belongs to the process.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - no call changes its protocol.
- docs/adr/0015-errors-are-typed.md - no new `Error` variant; the close ignores the same typed errors as today.
- docs/adr/0016-siri-uses-companion-first.md - not changed.
- docs/adr/0018-scope-is-a-remote-control-with-a-display.md - the Siri Remote and Top Shelf messages of the iPhone start are not sent, because the library has no such features.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - a part that fails in the device test is taken out before the commit; the session part has no fallback at run time, so a form that the oldest tvOS version that is available refuses is not shipped (design.md D3). A device that stops sending `_siriEndpoint` is not such a failure: the iPhone remote does not get that request either (design.md D2).
- docs/adr/0022-now-playing-is-mrp-with-companion-merged.md - the now playing registration and its fetch keep their place after `TVRCSessionStart`.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the tests of the connect deadline, the 2 s close wait and the no-answer cases use a paused clock or mark their own limit.
- docs/adr/0033-a-pressed-key-is-always-released-no-release-without-a-press.md - not changed; the close messages skip the outbox limit as the releases do, and a dropped `close` still stops the session.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the new log lines show message identifiers and transaction ids only.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - `_btHP` and the transaction id step add no allocation; `dispatch_allocations` and the Siri allocation tests still pass; no new call on a hot path, so no new allocation test.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it does not change or correct data from the device. It changes what ratv sends.
- docs/adr/0040-public-values-are-typed.md - the message structs of `ratv-companion` mirror the wire and are not non-exhaustive; `ratv` gets no new public type.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - nothing of one driver is in the library.
- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - stays in force for Siri. That change kept the `_siriEndpoint` registration; this change removes it, as ADR 0045 and the maintainer decided. The answer to `_siriEndpoint` does not change.

Not touched by this change: 0001, 0011, 0013, 0017, 0020, 0024, 0026, 0027, 0028, 0029, 0031, 0034, 0035, 0038, 0041, 0043, 0046.

## Repository-Level ADRs Created

- docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md - over Companion, ratv sends what the iPhone remote sends in every part of the connection, part by part, and can fall back to an older form for older tvOS; values that the code read does not show stay; messages that only ratv sends stay.

## Notes

- ADR 0044 is not edited and not superseded. ADR 0045 widens the same rule from Siri to the whole Companion connection.
- ADR 0045 is the shared decision of all changes that make the Companion connection follow the iPhone remote. This change is the first of them and creates it.
- Kept differences that ADR 0045 asks to name, all in design.md: the `_siriEndpoint` registration is removed for good, the `SystemStatus` and `_iMC` registrations stay, the Siri Remote and Top Shelf messages are not sent, `SiriStatus` is always registered (D2); the `_systemInfo` values that the code read does not show stay (D3); `_rT` in the answer to an unknown request is always 0 (D4); one wait of 2 s at close also covers `TVRCSessionStop`, no registration of `SystemStatus` is removed, a late `_touchStart` answer gives no `_touchStop`, and `_touchStart` and `_tiStart` are sent at the deadline when `TVRCSessionStart` has no answer and also after an error answer to it, where the iPhone remote waits for the answer (D1, D5).
