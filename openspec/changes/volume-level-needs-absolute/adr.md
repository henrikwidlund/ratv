# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-21
- Reviewer: `@henrikwidlund`
- Change: volume-level-needs-absolute

## In-Force ADR Context Reviewed

- docs/adr/0003-one-crate-per-protocol-layer.md - the type and the rule live in `ratv-mrp`, which has no I/O; `ratv` re-exports the type.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv (the source of the `.proto` comment) and pyatv disagree on the bits; the device capture (flags 1, keys work, no level) fits the pyatv and Apple MediaRemote layout, so that layout is used.
- docs/adr/0006-parsers-are-fuzzed.md - the fuzz target `mrp` gets an invariant for the new rule.
- docs/adr/0013-mrp-code-is-generated-and-committed.md - the fixed comment is in the generated rustdoc, so `generated.rs` is made again and committed.
- docs/adr/0018-scope-is-a-remote-control-with-a-display.md - the level is shown to users, so a wrong 0 is a display bug.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - `set_volume` and `set_output_volume` stay when the flags lack `ABSOLUTE` (maintainer, 2026-12-21); they work on devices with `ABSOLUTE`, and a set over HDMI-CEC was not tested.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - a 0.0 without the Absolute flag is not a level; `None` is the fact, and `capabilities` still holds the raw flags.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - `VolumeState::apply` is a hot path; the allocation test checks that the rule allocates nothing.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the change rests on a capture from a real Apple TV with HDMI-CEC audio, named in proposal.md.
- docs/adr/0040-public-values-are-typed.md - the meaning of the volume flags is now known (Apple MediaRemote, pyatv and the capture), so by this ADR they become a newtype with typed constants and a public raw field, like `MediaControlFlags`. The ADR names `capabilities` as an example of a raw value; that example no longer holds, the rule itself does. Only the value 1 was seen on a device; the bit meanings come from Apple MediaRemote and pyatv, and the value 1 fits them. The maintainer counts this as known and chose the newtype on 2026-12-21.
- docs/adr/0041-relative-volume-and-fades-wait-for-a-device-test.md - relative volume stays out of `AppleTv`; the device test of 2026-12-21 failed (error 36 and 37), so this change does not add it.

## Repository-Level ADRs Created

- None: the change follows ADR 0040, and the level rule is behavior of one capability, recorded in the spec delta.
