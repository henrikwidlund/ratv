# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-29
- Reviewer: `@henrikwidlund`
- Change: airplay-password

## In-Force ADR Context Reviewed

- docs/adr/0002-protocol-crates-are-sans-io.md - the challenge parser and the header live in `ratv-airplay`; the retry lives in `ratv`.
- docs/adr/0003-one-crate-per-protocol-layer.md - `md-5` is a dependency of `ratv-airplay` only.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv has no password code; pyatv has Digest code and a report; the device test decides.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - the challenge header is bounded and only printable ASCII is taken.
- docs/adr/0006-parsers-are-fuzzed.md - the fuzz targets `http` and `challenge` run the challenge parser.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - the retry uses the step timeout.
- docs/adr/0009-connections-close-cleanly-within-one-second.md - a failed challenge sends TEARDOWN and closes as every failed step.
- docs/adr/0010-the-caller-owns-reconnects.md - the host connects MRP again with `connect_missing` after it has the password.
- docs/adr/0011-logs-use-tracing-with-session-spans.md - the new `debug` line is logged by `ratv`, inside the session span.
- docs/adr/0015-errors-are-typed.md - two variants instead of a status number.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - the answer with a password is released only after the device test passed.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - the library gives two errors; the host owns the texts and the prompt.
- docs/adr/0026-pure-rust-edition-2024-msrv-1-100.md - `md-5` is pure Rust and must build with Rust 1.100.
- docs/adr/0028-dual-license-mit-or-apache-2-0.md - `md-5` is MIT OR Apache-2.0.
- docs/adr/0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md - the option exists in every feature set that has `ClientOptions`; the helpers and `md-5` only with `mrp`.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the password, the hash and the header value are never logged or shown by `Debug`; the password is a `SecretString` and the hash is kept in `Zeroizing`.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - the feedback request with a password has an allocation test.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the challenge was seen on our device; the answer is from a public report and is checked on the device before the code is final.
- docs/adr/0040-public-values-are-typed.md - typed error variants and a typed secret.
- docs/adr/0046-mrp-follows-the-ios-mediaremoted.md - it covers MRP messages, not the RTSP layer; the user name `AirPlay` is not claimed to be the value of iOS.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.

## Notes

The choice of a connect option over a field of `Credentials` is recorded in `design.md`.
