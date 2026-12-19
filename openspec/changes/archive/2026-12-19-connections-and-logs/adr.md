# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-19
- Reviewer: `@henrikwidlund`
- Change: connections-and-logs

## In-Force ADR Context Reviewed

- docs/adr/0001-adopt-openspec.md - the workflow; this change records behavior that the code has.
- docs/adr/0002-protocol-crates-are-sans-io.md - the protocol crates do no I/O; the `ratv` crate owns the sockets.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - the source of the MRP `.proto` files.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - frame, head, body and data stream limits.
- docs/adr/0006-parsers-are-fuzzed.md - the `companion`, `http`, `datastream` and `mrp` fuzz targets.

## Repository-Level ADRs Created

- docs/adr/0007-one-background-task-per-connection.md - one task owns the sockets; calls use a bounded outbox and match answers by id.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - connect, write and close go through wrappers with limits; clippy bans direct calls.
- docs/adr/0009-connections-close-cleanly-within-one-second.md - every close drains the socket, bounded by 1 s; MRP sends TEARDOWN.
- docs/adr/0010-the-caller-owns-reconnects.md - no automatic reconnect; the library reports the close and offers `connect_missing`.
- docs/adr/0011-logs-use-tracing-with-session-spans.md - optional `tracing`, `session` spans at level `error`.
- docs/adr/0012-personal-data-and-secrets-stay-out-of-logs.md - no secrets or personal data in logs; `Debug` of the connection buffers shows lengths only; `sensitive-logs` for tests.
- docs/adr/0013-mrp-code-is-generated-and-committed.md - `proto-gen` output is committed and checked in CI.

## Notes

ADRs 0007, 0012 and 0013 have reconstructed reasons; 0011 has a reconstructed reason for the choice
of `tracing` and for the rejected `log` crate; 0008 has reconstructed reasons for both rejected
alternatives, and 0010 for the alternative that was not chosen. ADR 0010 is a decision of the
maintainer. Each says so in its text.