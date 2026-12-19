# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-19
- Reviewer: `@henrikwidlund`
- Change: build-and-quality

## In-Force ADR Context Reviewed

- docs/adr/0001-adopt-openspec.md - the workflow this change follows; the backfill records behavior at `eb855fe`.
- docs/adr/0002-protocol-crates-are-sans-io.md - the protocol crates build and test without sockets, which the fuzz targets and allocation tests rely on.
- docs/adr/0003-one-crate-per-protocol-layer.md - the crates and features that `build-features-and-platforms` lists.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - the reason for the fuzz targets that `quality-gates` lists.
- docs/adr/0006-parsers-are-fuzzed.md - the fuzz rules, the separate fuzz workspace and the lock file script.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - the `clippy.toml` socket rules that `quality-gates` checks.
- docs/adr/0009-connections-close-cleanly-within-one-second.md - the clean close that the fake devices check.
- docs/adr/0012-personal-data-and-secrets-stay-out-of-logs.md - the log test that CI runs with and without `sensitive-logs`.
- docs/adr/0013-mrp-code-is-generated-and-committed.md - the generated code check in CI.
- docs/adr/0025-performance-first-allocations-are-measured.md - the allocation tests and benches.

## Repository-Level ADRs Created

- docs/adr/0026-pure-rust-edition-2024-msrv-1-100.md - pure Rust, Linux, macOS and Windows on x64 and arm64, edition 2024, MSRV 1.100, the `embedded` profile.
- docs/adr/0027-strict-workspace-lints.md - `unsafe` and non-ASCII identifiers forbidden, clippy `pedantic`, `nursery`, `cargo` and `unwrap_used`, warnings fail CI.
- docs/adr/0028-dual-license-mit-or-apache-2-0.md - MIT OR Apache-2.0, dependency license allow list, crates.io sources only.
- docs/adr/0029-ship-the-bunatv-license-with-ratv-mrp.md - `LICENSE-MIT-bunatv` in the `ratv-mrp` package.
- docs/adr/0030-every-feature-set-is-checked-in-ci.md - the per-feature loop, coverage limit and job time limits.
- docs/adr/0031-releases-come-from-tags.md - tag releases with trusted publishing and no build while the token is set; git only until the first release.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - event waits, `WAIT_LIMIT`, the limit comments, loopback fakes that close cleanly.

## Notes

ADRs 0002 to 0025 are written by the other backfill changes of the same day.
