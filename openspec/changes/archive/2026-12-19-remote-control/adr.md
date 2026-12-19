# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-19
- Reviewer: `@henrikwidlund`
- Change: remote-control

## In-Force ADR Context Reviewed

- docs/adr/0001-adopt-openspec.md - the workflow this change follows; this change is part of the backfill it names.
- docs/adr/0003-one-crate-per-protocol-layer.md - unused protocol messages stay public in the protocol crates (ADR 0018).
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - a device test decides whether a feature from the references is kept (ADR 0019).
- docs/adr/0007-one-background-task-per-connection.md - the outbox that releases skip.
- docs/adr/0009-connections-close-cleanly-within-one-second.md - the drop of the last clone closes the connection cleanly; a held key keeps a clone, so its connection stays open until the guard is dropped (ADR 0021).
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - keys use Companion first, playback and volume MRP first.
- docs/adr/0015-errors-are-typed.md - `Error::NotListed`, `Error::NoChapter`, `Error::NoTextField`, `Error::VolumeNotAvailable`.
- docs/adr/0016-siri-uses-companion-first.md - the Siri hold release is specified in `siri-voice-input`.
- docs/adr/0023-tvos-quirks-are-handled-only-with-device-evidence.md - data from the device is changed only for quirks that a real device showed; ADR 0019 applies the same test to features. It does not cover the tvOS 27 wake delay in `turn_on`.

## Repository-Level ADRs Created

- docs/adr/0018-scope-is-a-remote-control-with-a-display.md - the library covers what a remote control with a display needs; AirPods modes, game controller, multi-room audio beyond the speaker group of the Apple TV itself, handoff, playing given content, Top Shelf, TV app Up Next and iPod-era commands are out of scope.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - a feature that a real device does not perform is left out or removed; probe code may stay in `docs/` for a retest.
- docs/adr/0020-playback-follows-the-apps-command-list.md - playback calls check the app's MRP command list, use another way or fail with `NotListed`, and wait for the list after connect.
- docs/adr/0021-a-pressed-key-is-always-released.md - every press, hold and touch sends its release, also on failure or a dropped future; held keys are guards.

## Notes

ADRs 0003, 0004, 0007, 0009, 0014, 0015, 0016 and 0023 are written in other changes of the same
backfill.
