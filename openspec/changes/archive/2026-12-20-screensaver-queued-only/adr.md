# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-19
- Reviewer: `@henrikwidlund`
- Change: screensaver-queued-only

## In-Force ADR Context Reviewed

- docs/adr/0007-one-background-task-per-connection.md - events go through the same outbox as requests.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - `key` and `double_tap` route `Key::Screensaver` to Companion.
- docs/adr/0021-a-pressed-key-is-always-released.md - the `double_tap` guard queues the release on failure.
- docs/adr/0023-tvos-quirks-are-handled-only-with-device-evidence.md - the device test in tasks.md checks that the device does not answer the button.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the new tests use an own limit with a comment.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.
