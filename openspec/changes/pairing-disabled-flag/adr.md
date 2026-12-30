# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-30
- Reviewer: `@henrikwidlund`
- Change: pairing-disabled-flag

## In-Force ADR Context Reviewed

The ADRs in the list below were read. The other ADRs were not read in full for this change: it
adds one getter to `ratv-discovery`, one check to a fuzz target and one probe, and no
dependency.

- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv does not read the two values; pyatv does, and the values of the device agree with it.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - a value that is not of the known form gives no value.
- docs/adr/0006-parsers-are-fuzzed.md - the `dns` target calls the new getter and checks its result.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - only the values seen on our device are given a meaning; `acl` `2` and `rpFl` bit `0x20` are not.
- docs/adr/0040-public-values-are-typed.md - a typed getter replaces the read of two raw TXT values.
- docs/adr/0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md - the target builds the `acl` and `rpFl` entries.
- docs/adr/0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md - the break checks of the new check use its proof.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.

## Notes

The choice of one getter with `Option<bool>` and of the two sources is recorded in `design.md`.
