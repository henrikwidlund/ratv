# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-20
- Reviewer: `@henrikwidlund`
- Change: skip-while-paused-seeks

## In-Force ADR Context Reviewed

- docs/adr/0020-playback-follows-the-apps-command-list.md - the seek needs `SeekToPlaybackPosition` in the list.
- docs/adr/0023-tvos-quirks-are-handled-only-with-device-evidence.md - the dropped skips were measured on tvOS 27.2.1.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - the seek goes over MRP, as `seek` does.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the debug line logs seconds and positions only.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - no allocation on the skip path.

## Repository-Level ADRs Created

- docs/adr/0038-a-skip-while-paused-is-a-seek.md
