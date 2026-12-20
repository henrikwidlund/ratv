# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-20
- Reviewer: `@henrikwidlund`
- Change: companion-power-and-tap-fixes

## In-Force ADR Context Reviewed

- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - instance names from answers are cut to a valid label.
- docs/adr/0006-parsers-are-fuzzed.md - the DNS writer is not a parser; the dns fuzz target already reaches it.
- docs/adr/0007-one-background-task-per-connection.md - `turn_on` reads the link state that the task sets.
- docs/adr/0021-a-pressed-key-is-always-released.md - superseded by ADR 0033 in this change.
- docs/adr/0023-tvos-quirks-are-handled-only-with-device-evidence.md - the wake wait keeps the tvOS 27 rule; the device test in tasks.md checks the new start.
- docs/adr/0025-performance-first-allocations-are-measured.md - no new allocation.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the new tests use `WAIT_LIMIT` or paused time.

## Repository-Level ADRs Created

- docs/adr/0033-a-pressed-key-is-always-released-no-release-without-a-press.md - supersedes ADR 0021: the Companion `double_tap` guard sends no release when its first press was not sent.
