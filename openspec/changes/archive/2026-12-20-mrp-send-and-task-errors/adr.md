# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-19
- Reviewer: `@henrikwidlund`
- Change: mrp-send-and-task-errors

## In-Force ADR Context Reviewed

- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - every buffer is bounded; the new limit bounds one message from a caller.
- docs/adr/0007-one-background-task-per-connection.md - the task owns the connection; the close guard reports why it ended.
- docs/adr/0015-errors-are-typed.md - the new variants `Error::TaskPanicked` and `Argument::MessageSize`.
- docs/adr/0016-siri-uses-companion-first.md - the change touches only the MRP Siri path.
- docs/adr/0025-performance-first-allocations-are-measured.md - the size check adds one compare and no allocation.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.
