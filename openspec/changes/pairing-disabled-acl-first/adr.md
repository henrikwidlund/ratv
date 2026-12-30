# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-30
- Reviewer: `@henrikwidlund`
- Change: pairing-disabled-acl-first

## In-Force ADR Context Reviewed

- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - pyatv reads only `acl`; the device run decides which value is first.
- docs/adr/0017-readme-for-users-architecture-for-contributors.md - the measured delays go into `crates/ratv/README.md`.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - the getter gives the fact; the host owns what it does with it.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the order of the two TXT values was measured on our device.
- docs/adr/0040-public-values-are-typed.md - the result stays `Option<bool>`.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.

## Notes

The rule "the AirPlay value first" is recorded in `design.md`.
