# ADR 0036 — Personal data and secrets stay out of logs and Debug output

|                |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| **Status**     | Accepted, supersedes ADR-0012                                      |
| **Supersedes** | [ADR 0012](0012-personal-data-and-secrets-stay-out-of-logs.md)     |
| **Date**       | 2026-12-20                                                         |
| **Deciders**   | `@henrikwidlund`                                                   |
| **Related**    | [ADR 0011](0011-logs-use-tracing-with-session-spans.md), `logging-and-privacy`, OpenSpec change `debug-privacy`, [README.md](../../README.md), [crates/ratv/tests/logs.rs](../../crates/ratv/tests/logs.rs) |

## Context

ADR 0012 keeps secrets and personal data out of the library's logs. It let the clients, `AppleTv`,
`Account` and `TextSession` (replaced by `TextPayload` later) show all their fields in `Debug`, down
to the messages that wait in the outbox. A caller who prints one of them with `{:?}` then puts text
input, account data or Siri audio into their own logs. `Debug` output often ends up in logs and bug
reports.

## Decision

- Without the feature `sensitive-logs`, credentials, keys, PINs, text input, account data and audio
  are not logged. PINs and keys are never logged and are not shown by `Debug`. Message logs name a
  message by its kind or id, not by its content; the Companion lines for a received message and for
  an invalid OPACK payload also give its size.
- `Debug` of `Connection`, `Channel`, `DataStream` and the outbox of the Companion and MRP clients
  shows buffer lengths, counts and flags only, so `Debug` of the clients and `AppleTv` shows no
  message bytes. `Debug` of `Siri` has no audio. `Debug` of `Account` and `TextPayload`
  (`TextSession` when this was written) shows the lengths of their fields only. These rules hold
  also with `sensitive-logs`: the feature is about the library's logs, and a caller can read the
  public fields.
- Secret values are cleared after use (`Zeroizing`).
- Full messages, and the fields of MRP messages during Siri, are logged only with the feature
  `sensitive-logs`, which is for tests and debugging. PINs and keys stay out also then.
- A test (`crates/ratv/tests/logs.rs`) checks the logs for the PIN and the keys in every common
  form, with and without the feature. CI runs it both ways.

Reason for secrets: logs are used to debug what users report. For the Apple TV driver, the
maintainer chose on 2026-11-25 to hide the PIN and keys and keep the other data, because "we need
the other things for debugging if someone says it doesn't work".

Reason (reconstructed) for personal data: logs are often shared or stored away from the device, so
they must not hold the user's personal data. A caller's own logs of `Debug` output are shared the
same way.

Alternatives considered:

- **Full `Debug` output with `sensitive-logs`.** Rejected: two code paths to test, and the caller
  can print the fields.
- **Hand-written `Debug` on the clients instead of the outbox.** Rejected: it hides fields that
  help to debug, and `AppleTv` would need the same rule.

## Consequences

**Positive**

- A user can share `trace` logs of the default build and `Debug` output of these types, and they
  show no secrets or personal data.

**Negative / costs**

- `{:?}` of an `Account` does not show the name; the caller reads the fields.
- Some protocol problems need a build with `sensitive-logs`.
- Each new log line, `Debug` impl and outbox field must be checked against this rule.
