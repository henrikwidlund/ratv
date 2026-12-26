# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: text-input-as-iphone-remote

## In-Force ADR Context Reviewed

All files in `docs/adr/` were read. Superseded and not in force: 0012, 0021, 0023, 0025, 0030; parts of 0004 and 0031. The ADRs that bind this change:

- docs/adr/0002-protocol-crates-are-sans-io.md - the reader `payload` and the builder `edit_text` do no I/O and read no clock; the session, the waits, the kept state and the random epoch and the counter of `sourceRevision` are in `ratv`.
- docs/adr/0003-one-crate-per-protocol-layer.md - the public items of `ratv-companion` are library API, so the replaced reader and builders are named as breaking for that crate.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv do not show these details; a real Apple TV still decides, so the change has a device trace before the client code and a device test before the commit.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - the text payload of the device is bounded by the frame limit and the binary plist decoder; the kept state is one field that is replaced; a payload that cannot be read sets "not readable" and nothing else (design.md, "Bounds").
- docs/adr/0006-parsers-are-fuzzed.md - the changed reader is called from the `companion` and `archive` fuzz targets, with asserts for its bounds.
- docs/adr/0007-one-background-task-per-connection.md - no new task; the task of the connection reads the `_tiStart` answers and the text events and sets the state.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - no new socket call; a wait for `_tiStart` ends at the request time limit or at the close.
- docs/adr/0010-the-caller-owns-reconnects.md - the text session and the kept state belong to one connection and start again with a new connect.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - the new calls `text_field` and `delete_text` are Companion only, as the other text calls. The rustdoc table and the README get them.
- docs/adr/0015-errors-are-typed.md - no new `Error` variant and no new `Argument` value; every case maps to an error that exists (design.md, "Public API").
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - a part that fails in the device test is not shipped; design.md names what changes for each result.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - `text_field` and `Event::TextInputChanged` report what the device sent; no display rule.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the tests of a `_tiStart` without an answer use a paused clock or mark their own limit.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the text state is text input: it is logged only with `sensitive-logs`, `Debug` of `TextField`, `TextPayload`, `TextDocument`, `TextTraits` and `TextEdit` shows lengths only, `Debug` of the clients shows only whether a field is kept, the text events carry no text, and the state is dropped at close.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - no hot path gets an allocation; `dispatch_allocations` stays and must pass. A text event is not a hot path.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it changes what ratv sends, and reads what the iPhone remote reads. The rule for `forwardDeletionCount` is added only with the evidence of the device probe (design.md D4).
- docs/adr/0040-public-values-are-typed.md - `TextField` and the payload structs are non-exhaustive and typed; the session UUID is a 16-byte array.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - the new calls are generic; nothing of one driver is in the library.
- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - stays in force for Siri; not touched.
- docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md - the rule that this change follows for text input. It asks that a kept difference is named with its reason; see "Notes".

Read and not touched by this change: 0001, 0009, 0011, 0013, 0016, 0017, 0018, 0020, 0022, 0026, 0027, 0028, 0029, 0031, 0033, 0034, 0035, 0038, 0041, 0043, 0046 (MRP only). ADR 0009 covers the close; the `_tiStop` of the close is in the change `companion-session-as-iphone-remote`.

## New Dependency

- `unicode-segmentation` (MIT OR Apache-2.0), in `ratv` with the feature `companion`, approved by the maintainer on 2026-12-25. It finds the grapheme clusters for `delete_text` (design.md D4). The task that adds it checks the license against `deny.toml` first.

## Repository-Level ADRs Created

None. ADR 0045 holds the decision. This change adds no decision that binds later changes.

## Notes

- Kept differences that ADR 0045 asks to name, each with its reason in design.md:
  - `inputSourceState` is not sent in `_tiC`. Decided by the maintainer on 2026-12-24. A made-up input mode could switch the keyboard language of the device, and the iPhone also sends operations without the key (design.md D5).
  - An error answer to `_tiStart` does not close the connection; the next text call sends `_tiStart` again (design.md D1).
  - A text payload without `_tiV` is read (design.md D2).
  - `delete_text(count)` takes grapheme clusters and sends the count as is, the unit of the device; the iPhone has no such call, it sends what its keyboard gives (design.md D4).
  - Only if the device probe shows that text after the cursor stays: `set_text` and `clear_text` send `forwardDeletionCount` too (design.md D4).
- ADR 0045 is not edited by this change.
