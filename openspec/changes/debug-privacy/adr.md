# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-20
- Reviewer: `@henrikwidlund`
- Change: debug-privacy

## In-Force ADR Context Reviewed

- docs/adr/0012-personal-data-and-secrets-stay-out-of-logs.md - superseded by ADR 0036 in this change.
- docs/adr/0011-logs-use-tracing-with-session-spans.md - no log line changes.
- docs/adr/0025-performance-first-allocations-are-measured.md - `Debug` is not on a hot path; no new allocation.

## Repository-Level ADRs Created

- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - supersedes ADR 0012: `Debug` of the clients, `AppleTv`, `Account` and `TextSession` shows lengths, not content.
