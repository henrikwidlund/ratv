# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-30
- Reviewer: `@henrikwidlund`
- Change: refuse-empty-airplay-password

## In-Force ADR Context Reviewed

- docs/adr/0012-personal-data-and-secrets-stay-out-of-logs.md - the check reads the password and logs nothing.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - the library names the argument; the host owns the message to the user.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - the rule is a check of our own input, not a tvOS quirk; the lock after 7 wrong tries is device data.
- docs/adr/0040-public-values-are-typed.md - the error names the argument with `Argument::Password`.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change.

## Notes

The rule "the check sits in `ClientOptions::check`" is recorded in `design.md`.
