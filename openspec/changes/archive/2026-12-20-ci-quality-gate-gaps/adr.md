# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-20
- Reviewer: `@henrikwidlund`
- Change: ci-quality-gate-gaps

## In-Force ADR Context Reviewed

- docs/adr/0001-adopt-openspec.md - the weekly check of the pinned OpenSpec version.
- docs/adr/0006-parsers-are-fuzzed.md - the `dns` target closes the gap that the ADR names; the ADR states the gap at its own date, so it stays as it is.
- docs/adr/0013-mrp-code-is-generated-and-committed.md - `payloads.rs` is generated code, like `generated.rs`.
- docs/adr/0025-performance-first-allocations-are-measured.md - the allocation tests check the result of each measured call.
- docs/adr/0028-dual-license-mit-or-apache-2-0.md - the license rules of `deny.toml`; the new requirement covers the other rules.
- docs/adr/0030-every-feature-set-is-checked-in-ci.md - lists the feature sets that this change extends.
- docs/adr/0031-releases-come-from-tags.md - a failing docsrs job blocks a release, as any failing CI job does.

## Repository-Level ADRs Created

- docs/adr/0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md - supersedes ADR 0030: nine feature sets.
- docs/adr/0035-ci-builds-the-docs-as-docs-rs-does.md - the docs.rs job.
