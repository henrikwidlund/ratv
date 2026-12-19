# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-19
- Reviewer: `@henrikwidlund`
- Change: apple-tv-handle-and-siri

## In-Force ADR Context Reviewed

- docs/adr/0001-adopt-openspec.md - the workflow this change follows.
- docs/adr/0002-protocol-crates-are-sans-io.md - Siri messages are built in the protocol crates; `ratv` sends them.
- docs/adr/0003-one-crate-per-protocol-layer.md - `AppleTv` and `Siri` exist only with both protocol features.
- docs/adr/0007-one-background-task-per-connection.md - each client of the handle has its own task; Siri audio and releases go through its outbox.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - `finish` waits at most `timeout` for MRP recording.
- docs/adr/0009-connections-close-cleanly-within-one-second.md - `AppleTv::close` closes both clients this way.
- docs/adr/0010-the-caller-owns-reconnects.md - `closed`, `closed_protocol`, `connect_missing` and `is_transient` serve this rule.
- docs/adr/0012-personal-data-and-secrets-stay-out-of-logs.md - `Debug` of `Siri` shows no audio.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - reason for some one-protocol rows of the protocol table.
- docs/adr/0020-playback-follows-the-apps-command-list.md - the command list rule of the playback rows.
- docs/adr/0021-a-pressed-key-is-always-released.md - the Siri release follows the same rule.

## Repository-Level ADRs Created

- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - `AppleTv` uses a fixed table: one protocol per call, or "A, else B" with an open connection first.
- docs/adr/0015-errors-are-typed.md - callers never match error text: typed variants and `is_*` helpers that look through pairing steps.
- docs/adr/0016-siri-uses-companion-first.md - Siri uses Companion as the iPhone remote does, MRP only when Companion is not open.
- docs/adr/0017-readme-for-users-architecture-for-contributors.md - user docs in the crate README, internals and diagrams in docs/ARCHITECTURE.md, all in simple American English.

## Notes

ADRs 0002 to 0013 and 0018 to 0032 come from the other changes archived on 2026-12-19. The
links above use their file names in `docs/adr`.
