# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: keys-as-iphone-remote

## In-Force ADR Context Reviewed

All files in `docs/adr/` were read. Superseded and not in force: 0012, 0021, 0023, 0025, 0030; parts of 0004 and 0031. The ADRs that bind this change:

- docs/adr/0002-protocol-crates-are-sans-io.md - `HidCommand` and `HidClick` stay plain message types; the order, the waits and the deadline of `press` are in `ratv`.
- docs/adr/0003-one-crate-per-protocol-layer.md - the public items of `ratv-companion` are library API, so the changed `HidCommand` names are named as breaking for that crate.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv do not show these details; a real Apple TV still decides, so the change has two device runs.
- docs/adr/0006-parsers-are-fuzzed.md - no parser changes: `HidCommand` is only written, never read. No fuzz target changes.
- docs/adr/0007-one-background-task-per-connection.md - no new task; `press` and `click` queue into the outbox of the connection.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - `press` has one deadline for both answers and `click` has the request limit; no new socket call.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - `click` is a button call and follows the row "buttons: Companion, else MRP". `control_center` sends a code without an MRP button, so it needs Companion, as a Companion-only key in that row. The table of the ADR does not change. `Key::Mute` follows the same row when the device test of design.md D2 passes.
- docs/adr/0015-errors-are-typed.md - no new `Error` variant and no new `Argument` value; `click` returns the errors that `press` and `request` return today.
- docs/adr/0016-siri-uses-companion-first.md - not changed; the Siri key uses the same `HidClick` message as the new `click`.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - each of the codes 15, 16, 18 and 19 and the MRP button `Mute` is tested on a device. The MRP mapping of `Key::Mute` is shipped only when its test passes. The ADR is not edited. See "Notes" for the part of it that this change makes out of date.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the tests of the no-answer cases use a paused clock or mark their own limit.
- docs/adr/0033-a-pressed-key-is-always-released-no-release-without-a-press.md - `press` queues down and up together under one lock, and the outbox is sent as one batch, so the device gets both or neither; `control_center` is a `press`; `click` needs no release, because the device makes the key up itself.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - a new allocation test measures `press`; each measured call asserts that the device got both events of a key that differs from the call before.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it does not change or correct data from the device. It changes what ratv sends.
- docs/adr/0040-public-values-are-typed.md - keys stay enum values; no number or string is added to the API.
- docs/adr/0041-relative-volume-and-fades-wait-for-a-device-test.md - not touched; the Mute key is a key, not a volume call, and `set_muted` does not change.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - the new key names and `click` are generic; nothing of one driver is in the library.
- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - stays in force for Siri; its Menu rule is kept for a Menu click.
- docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md - the rule that this change applies to the keys. Its Context names the bug of the codes 15, 16, 18 and 19. Its rule "A key that shows no effect in the device test stays" is the rule for `Key::PageUp`, `Key::PageDown`, `Key::Mute` and `Key::Power` here.

Read and not touched by this change: 0001, 0005, 0009, 0010, 0011, 0013, 0017, 0018, 0020, 0022, 0024, 0026, 0027, 0028, 0029, 0031, 0034, 0035, 0036, 0038, 0043, 0046.

## Repository-Level ADRs Created

- docs/adr/0047-the-kept-key-with-no-effect-was-code-18-the-mute-key.md - supersedes only the `Key::PageUp` part of ADR 0019; approved by the maintainer on 2026-12-25 (tasks.md 1.2). See "Notes".

## Notes

- ADR 0045 is the decision for this change. It is not edited.
- ADR 0019 keeps `Key::PageUp`, "though it did nothing on the test device". That result belongs to code 18, which this change names `Key::Mute`. On the test device with tvOS 27.3, code 18 muted the content (2026-12-24). ADR 0019 also lists `Key::PageUp` as one of exactly three kept features that did not fully work. The rule that such a key stays is already in ADR 0045 ("A key that shows no effect in the device test stays"). ADR 0045 supersedes nothing, and an accepted ADR is never edited, so the out-of-date part of ADR 0019 needs a new ADR. That ADR only supersedes the `Key::PageUp` part of ADR 0019 (the entry in the list of kept features and the consequence about `Key::PageUp`) and points to ADR 0045 for the rule; it does not state the rule again. Task 1.2 writes it with the next free number, with the approval of the maintainer, and adds it to the list above.
- Kept differences that ADR 0045 asks to name: ratv sends `Key::Mute` and `Key::Power` in every state, while the iPhone shows these buttons only in some states (design.md D1); `control_center` presses code 19, while the iPhone holds Home for 2.0 s (design.md D3); `turn_on` and `turn_off` send Wake and Sleep, while the power button of the iPhone sends the Power key (the iPhone also has Wake and Sleep in its set of supported buttons); `hold`, `double_tap` and `Key::TopMenu` have no match in the iPhone remote and stay (ADR 0045 removes no message).
