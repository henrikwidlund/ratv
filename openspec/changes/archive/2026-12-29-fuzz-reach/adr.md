# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-29
- Reviewer: `@henrikwidlund`
- Change: fuzz-reach

## In-Force ADR Context Reviewed

The ADRs that name fuzzing were found with a text search of `docs/adr/` and read. The other ADRs
were not read for this change: it touches only fuzz targets, docs and the spec.

- docs/adr/0001-adopt-openspec.md - the change follows the OpenSpec workflow.
- docs/adr/0002-protocol-crates-are-sans-io.md - the targets call the protocol crates with plain bytes; no socket is added.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - the built reads bring the limits of the binary plist decoder and of the HTTP parser into reach of a short run.
- docs/adr/0006-parsers-are-fuzzed.md - stays in force. "No corpus is stored" is kept: the change adds no corpus, no seeds and no dictionary. "Targets check results" is kept: the new reads use the same checks and add an exact compare for credentials. The `bplist` target skips its encode round trip for a value with more than 1 MiB of data bytes (design.md, Risks).
- docs/adr/0026-pure-rust-edition-2024-msrv-1-100.md - no new dependency in the fuzz crate.
- docs/adr/0027-strict-workspace-lints.md - the fuzz crate has no `[lints]`; clippy with all targets still runs on it.
- docs/adr/0028-dual-license-mit-or-apache-2-0.md - no new dependency, so no new license.
- docs/adr/0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md - the time limit of the weekly fuzz run does not change: each target still runs 60 s.

## Repository-Level ADRs Created

- docs/adr/0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md - a target builds the input parts that a 60 s run does not find, the reach of a new check is proved with a temporary panic in the first 10 s of a 60 s run, and no dictionary or seeds are added.

## Notes

- ADR 0049 supersedes nothing. It adds a rule next to ADR 0006.
- ADR 0030 is superseded by ADR 0034 and was not used.
