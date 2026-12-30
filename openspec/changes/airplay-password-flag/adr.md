# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-30
- Reviewer: `@henrikwidlund`
- Change: airplay-password-flag

## In-Force ADR Context Reviewed

The ADRs in the list below were read. The other ADRs were not read in full for this change: it
adds one getter to `ratv-discovery` and one check to a fuzz target, and no dependency.

- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv both name bit `0x80` the password bit; the two values of the device agree.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - a `flags` value that is not a hex number of at most 64 bits gives no value.
- docs/adr/0006-parsers-are-fuzzed.md - the `dns` target calls the new getter and checks its result.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the bit was seen on our device; `pw` and RAOP `sf` are not read.
- docs/adr/0040-public-values-are-typed.md - a typed getter replaces the read of the raw TXT value.
- docs/adr/0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md - the target builds a `flags` value of hex digits.
- docs/adr/0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md - the break checks of the new check use its proof.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.

## Notes

The choice of `Option<bool>` and of AirPlay `flags` as the only source is recorded in `design.md`.
