# ADR 0012 — Personal data and secrets stay out of logs

|                |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| **Status**     | Accepted                                                           |
| **Supersedes** | — (none)                                                           |
| **Date**       | 2026-12-19                                                         |
| **Deciders**   | `@henrikwidlund`                                                   |
| **Related**    | [ADR 0011](0011-logs-use-tracing-with-session-spans.md), `logging-and-privacy`, [change](../../openspec/changes/archive/2026-12-19-connections-and-logs/), [README.md](../../README.md), [crates/ratv/tests/logs.rs](../../crates/ratv/tests/logs.rs), `e24bcfc`, `f1abd7b`, `5e31380`, `b18d9a1`, `cc6e22a`, `ffacb61` |

## Context

The library handles pairing PINs, long-term keys, text that a user types, account names, Siri
audio and what the user watches. Debugging a protocol problem sometimes needs whole messages.

## Decision

- Without the feature `sensitive-logs`, credentials, keys, PINs, text input, account data and audio
  are not logged. PINs and keys are never logged and are not shown by `Debug`. Message logs name a
  message by its kind or id, not by its content; the Companion lines for a received message and for
  an invalid OPACK payload also give its size. `Debug` of `Connection`, `Channel` and `DataStream`
  shows buffer lengths only; `Debug` of `Siri` has no audio. Value types that a caller holds, such
  as `Account` and `TextSession` (replaced by `TextPayload` later), show their fields in `Debug`,
  and so do the clients and `AppleTv`, down to messages that wait in the outbox.
- Secret values are cleared after use (`Zeroizing`).
- Full messages, and the fields of MRP messages during Siri, are logged only with the feature
  `sensitive-logs`, which is for tests and debugging. PINs and keys stay out also then.
- A test (`crates/ratv/tests/logs.rs`) checks the logs for the PIN and the keys in every common
  form, with and without the feature. CI runs it both ways.

Reason (reconstructed): no source writes down the reason for the rule itself. The most likely
reason, based on the README "Logging" and the `sensitive-logs` comment in `crates/ratv/Cargo.toml`
("They can contain personal data"): logs are often shared or stored away from the device, so they
must not hold the user's secrets or personal data.

The log test is recorded in `e24bcfc`, `f1abd7b` and `5e31380`. The `Debug` of `Siri` without
audio came with `b18d9a1`. `cc6e22a` clears more pairing secrets after use and makes the `Debug`
of the connection buffers show lengths only. The `sensitive-logs` feature came with `ffacb61`,
whose commit message is only "Logging".

Alternatives considered:

- **Log full messages at `trace` always.** Rejected (reconstructed): a user who turns on `trace`
  for a bug report would share personal data without knowing it.

## Consequences

**Positive**

- A user can share `trace` logs of the default build, and they show no secrets or personal data.
- The log test fails when a new log line shows the PIN or a key.

**Negative / costs**

- Some protocol problems need a build with `sensitive-logs`.
- Each new log line and `Debug` impl must be checked against this rule.
