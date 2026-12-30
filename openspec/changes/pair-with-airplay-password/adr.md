# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-30
- Reviewer: `@henrikwidlund`
- Change: pair-with-airplay-password

## In-Force ADR Context Reviewed

- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv have no password pairing and no code for status 453; the device runs decide.
- docs/adr/0010-the-caller-owns-reconnects.md - the library does not wait or try again after `PasswordLocked`.
- docs/adr/0015-errors-are-typed.md - a variant and a helper for the lock in place of a status number; `Argument::Password` for the empty password.
- docs/adr/0017-readme-for-users-architecture-for-contributors.md - the user docs go into `crates/ratv/README.md`.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - AirPlay pairing with the password ships only after the device test passed.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - the library gives the errors; the host owns the prompt, the texts and the wait after a lock.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the password is a `SecretString`, is not kept and is never logged.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the missing PIN, the password as the secret and status 453 were seen on our device.
- docs/adr/0040-public-values-are-typed.md - typed error variants and a typed secret; `Argument` and `ratv_airplay::Error` are `#[non_exhaustive]`.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.

## Notes

The choice of a second finish method over a relaxed `finish`, and of a variant over a helper for
status 453, is recorded in `design.md`.
