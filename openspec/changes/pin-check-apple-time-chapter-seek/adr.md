# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-22
- Reviewer: `@henrikwidlund`
- Change: pin-check-apple-time-chapter-seek

## In-Force ADR Context Reviewed

- docs/adr/0002-protocol-crates-are-sans-io.md - `ratv_codec::time` reads no clock; the caller passes the time.
- docs/adr/0003-one-crate-per-protocol-layer.md - the shared conversion sits in `ratv-codec`, the layer below `ratv-mrp` and `ratv-companion`, so neither protocol crate depends on the other; the new public items are library API.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - `system_time` returns `None` for values that are not finite or out of range, and does not panic.
- docs/adr/0006-parsers-are-fuzzed.md - no parser changes; no fuzz target changes.
- docs/adr/0015-errors-are-typed.md - `finish` keeps `Error::InvalidArgument(Argument::Pin)`.
- docs/adr/0020-playback-follows-the-apps-command-list.md - when a chapter call seeks or sends the command does not change.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - `is_valid_pin` logs nothing.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - no hot path changes; the new functions do not allocate.
- docs/adr/0038-a-skip-while-paused-is-a-seek.md - a chapter seek joins the chain of seeks in the same way as `seek`.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the late report of a seek is the device evidence of ADR 0038; no new quirk is handled.
- docs/adr/0040-public-values-are-typed.md - `system_time` returns a `SystemTime`; MRP time stays `f64`, as in the existing API.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - every host that pairs needs the PIN rule, and every host that shows an MRP time needs the conversion; neither is shaped for one host.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.
