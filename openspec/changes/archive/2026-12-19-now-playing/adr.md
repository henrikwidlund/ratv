# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-19
- Reviewer: `@henrikwidlund`
- Change: now-playing

## In-Force ADR Context Reviewed

- docs/adr/0001-adopt-openspec.md - the workflow and the backfill this change is part of.
- docs/adr/0002-protocol-crates-are-sans-io.md - `NowPlayingState` and the Companion `NowPlaying` take messages and do no I/O; the `ratv` tasks run them.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - values that are not finite are dropped, unreadable archives change nothing, stored items do not keep the receive buffer.
- docs/adr/0006-parsers-are-fuzzed.md - the `mrp` and `archive` fuzz targets cover the now playing parsers.
- docs/adr/0007-one-background-task-per-connection.md - the now playing values go out on `watch` channels from the connection tasks.
- docs/adr/0012-personal-data-and-secrets-stay-out-of-logs.md - not affected; log lines are specified in `logging-and-privacy`.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - now playing is "MRP, with Companion merged in, else the one protocol of the handle"; artwork needs MRP.
- docs/adr/0015-errors-are-typed.md - `artwork` errors and the device code `CouldNotFindNowPlayingClient`.
- docs/adr/0020-playback-follows-the-apps-command-list.md - the command list and rate helpers that playback uses are specified here.

## Repository-Level ADRs Created

- docs/adr/0022-now-playing-is-mrp-with-companion-merged.md - MRP is the base; Companion gives state, rate and position when it changed them last, the image and the subtitle flag.
- docs/adr/0023-tvos-quirks-are-handled-only-with-device-evidence.md - device data is changed only for a quirk that data from a real device shows.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - one normalized value with an empty value and a known flag; display rules stay in the host.
- docs/adr/0025-performance-first-allocations-are-measured.md - hot paths avoid copies; allocation tests measure them; the now playing tests also assert each effect.

## Notes

ADRs 0002 to 0021 and 0026 to 0032 are written by the other backfill changes of the same day.
