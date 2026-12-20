# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-20
- Reviewer: `@henrikwidlund`
- Change: press-sleep-start

## In-Force ADR Context Reviewed

- docs/adr/0033-a-pressed-key-is-always-released-no-release-without-a-press.md - presses and releases do not change; the sleep start is set only after the click works.
- docs/adr/0025-performance-first-allocations-are-measured.md - no new allocation; other keys skip the lock.
- docs/adr/0007-one-background-task-per-connection.md - no new task.

## Repository-Level ADRs Created

None. The rule is narrow and lives in the `device-services` spec.
