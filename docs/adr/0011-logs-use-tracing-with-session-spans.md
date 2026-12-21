# ADR 0011 — Logs use tracing with session spans

|                |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| **Status**     | Accepted                                                           |
| **Supersedes** | — (none)                                                           |
| **Date**       | 2026-12-19                                                         |
| **Deciders**   | `@henrikwidlund`                                                   |
| **Related**    | [ADR 0012](0012-personal-data-and-secrets-stay-out-of-logs.md), `logging-and-privacy`, `build-features-and-platforms`, [change](../../openspec/changes/archive/2026-12-19-connections-and-logs/), [README.md](../../README.md), `42ed0d8`, `5fca6a8`, `c419872`, `63ebde7` |

## Context

A host often has several connections at once: Companion and MRP to one device, or several devices.
Its log lines must show which connection a line belongs to. The library also runs in hosts that
log at `info` or `warn` only, and in builds that want no logging dependency.

## Decision

- The `ratv` crate logs with `tracing`. The dependency is optional; `build-features-and-platforms`
  names the features that build it. The protocol crates do not log.
- Each connection and pairing runs in a span named `session` with `protocol`, `id` and, when there
  is one, `addr`.
  `AppleTv::connect` and `connect_missing` add a parent span with `protocol="apple tv"`.
- The `session` spans have level `error` and target `ratv::log`, so they are on at every level
  except `off`, and a `warn` line keeps the span fields at `info` and `warn`.
- Levels have fixed meanings: `warn` when something went wrong but the library goes on, `debug`
  for steps and failures, `trace` for each message.

Reason: `5fca6a8` puts the session span at level `error` "so warn lines at info keep its fields".
`c419872` adds the `apple tv` span, because connect logs were "outside any span". `63ebde7` makes
`tracing` optional.

Reason for tracing: `tracing` came with the first commit (`42ed0d8`, "Initial commit"). The
maintainer gave the reason later (2026-11-27): "the ratv library uses tracing so that logs can be
correlated within a request/action". Its spans carry the connection fields to every line without
passing them by hand.

Reason (reconstructed) for tracing: it is the common logging crate of the tokio ecosystem.

Alternatives considered:

- **The `log` crate.** Rejected (reconstructed): it has no spans, so every line would need the
  connection fields. `tracing` can still feed `log` with its `log` feature.
- **Spans at `debug` or `info`.** Rejected: `5fca6a8` puts the spans at `error` "so warn lines at
  info keep its fields"; at `debug`, a filter at `info` would drop the span fields; at `info`, a
  filter at `warn` would.

## Consequences

**Positive**

- Each line shows its connection, also from background tasks.
- A build without protocol features has no logging dependency.

**Negative / costs**

- With span events on, or with the `log` feature and no `tracing` subscriber, each new span shows
  as an `error` record. The README explains this.
- A filter for only one module, for example `ratv::mrp=debug`, turns the spans off.
