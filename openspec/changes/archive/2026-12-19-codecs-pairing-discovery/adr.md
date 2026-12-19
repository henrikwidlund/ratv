# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-19
- Reviewer: `@henrikwidlund`
- Change: codecs-pairing-discovery

## In-Force ADR Context Reviewed

- docs/adr/0001-adopt-openspec.md - the workflow this backfill follows; it asks for the past
  decisions as ADRs 0002 and up, with reconstructed reasons marked.
- docs/adr/0012-personal-data-and-secrets-stay-out-of-logs.md - pairing secrets are cleared after
  use and kept out of `Debug`; the log rules themselves are in `logging-and-privacy`.
- docs/adr/0015-errors-are-typed.md - pairing and scan errors are typed variants; the `is_*`
  helpers are in `error-model`.
- docs/adr/0025-performance-first-allocations-are-measured.md - the allocation rules of the codecs
  are counted by tests.
- docs/adr/0027-strict-workspace-lints.md - no `unsafe` code in the codecs.

## Repository-Level ADRs Created

- docs/adr/0002-protocol-crates-are-sans-io.md - the protocol crates do no I/O; `ratv` runs them
  with Tokio.
- docs/adr/0003-one-crate-per-protocol-layer.md - seven crates, one per layer, turned on by
  features; their public items are library API.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - protocol research reads bunatv,
  then pyatv; a real device decides.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - every parser bounds the work
  and memory that device data can cause and never panics.
- docs/adr/0006-parsers-are-fuzzed.md - each parser has a fuzz target, run weekly in CI.

## Notes

- ADRs 0012, 0015, 0025 and 0027 are written by other changes of the same backfill on the same day.
