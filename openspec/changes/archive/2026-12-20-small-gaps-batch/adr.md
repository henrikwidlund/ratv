# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-20
- Reviewer: `@henrikwidlund`
- Change: small-gaps-batch

## In-Force ADR Context Reviewed

- docs/adr/0025-performance-first-allocations-are-measured.md - superseded by ADR 0037 in this change.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - the TXT requirement writes down that bad UTF-8 is replaced, not refused; no parser change.
- docs/adr/0006-parsers-are-fuzzed.md - no parser change; the MRP fuzz target gets one more check.
- docs/adr/0002-protocol-crates-are-sans-io.md - the voice message reuse stays in `ratv`; `ratv-mrp` does not change.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the reused voice message drops the audio after each send; the log of the first packet still shows no audio.

## Repository-Level ADRs Created

- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - supersedes ADR 0025: every allocation test checks the effect of each measured call.
