# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-21
- Reviewer: `@henrikwidlund`
- Change: attest-in-own-job

## In-Force ADR Context Reviewed

- docs/adr/0031-releases-come-from-tags.md - the release workflow still attests the published `.crate` files; its consequence that the first version has no attestation is superseded by ADR 0043.

## Repository-Level ADRs Created

- docs/adr/0043-provenance-is-attested-in-its-own-job.md - a job that runs `actions/attest` runs no third-party action; every crate of the version is attested from crates.io; supersedes part of ADR 0031.
