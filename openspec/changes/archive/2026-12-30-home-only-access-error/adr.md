# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-30
- Reviewer: `@henrikwidlund`
- Change: home-only-access-error

## In-Force ADR Context Reviewed

- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv has no code for the setting, pyatv has no typed error for it; the device runs decide.
- docs/adr/0010-the-caller-owns-reconnects.md - the library does not try again after `AccessDenied`.
- docs/adr/0015-errors-are-typed.md - a variant and a helper in place of a status number, a state error and a missing field error.
- docs/adr/0017-readme-for-users-architecture-for-contributors.md - the user docs go into `crates/ratv/README.md`.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - the helper ships only after the device test shows it true for the three failures.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - the library gives the error; the host owns the text that tells the user to change the setting.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the empty pair-verify answer, status 403 and the Companion error code were seen on our device.
- docs/adr/0040-public-values-are-typed.md - a typed variant; `ratv_airplay::Error` and `ratv_companion::Error` are `#[non_exhaustive]`.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.

## Notes

The choice of one helper over a variant for each protocol, and the three mappings, are recorded
in `design.md`.
