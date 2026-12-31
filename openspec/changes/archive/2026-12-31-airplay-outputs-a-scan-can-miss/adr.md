# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-29
- Reviewer: Claude Code, for `@albaintor`
- Change: airplay-outputs-a-scan-can-miss

## In-Force ADR Context Reviewed

- docs/adr/0002-protocol-crates-are-sans-io.md - the collector only reads records; the time of each query stays in `ratv`.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - the order `psi`, then `pi` comes from pyatv.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - no new data is kept; the limits of the collector stay.
- docs/adr/0006-parsers-are-fuzzed.md - the fuzz target `dns` calls `output_uid`.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the fallback to `pi` is small and changes nothing for a device with `psi`; the maintainer asked for no more evidence.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.

## Notes

None.
