# ADR 0015 — Errors are typed; callers never match error text

|                |                                         |
| -------------- | --------------------------------------- |
| **Status**     | Accepted                                |
| **Supersedes** | — (none)                                |
| **Date**       | 2026-12-19                              |
| **Deciders**   | `@henrikwidlund`                        |
| **Related**    | `error-model`, [change](../../openspec/changes/archive/2026-12-19-apple-tv-handle-and-siri/), `92872ec`, `12c7d45`, `681a407`, `32215a5`, `3c208d9`, `469817b`, `5aff910`, `5fca6a8`, `71e026d`, `7e25a27`, `af64a2b` |

## Context

A caller of the library must decide what to do after an error: try the same call again, connect
again, scan again because the port changed, pair again, or give up. Early versions had errors
that held only text, for example the protocol in `NotConnected` and the argument in
`InvalidArgument` (`92872ec`), and invalid values and commands that the app does not list gave the
same error (`12c7d45`). Callers had to match the text.

## Decision

**Every error that a caller acts on is typed.**

1. `ratv::Error` has one variant per kind of failure. Values that a caller needs are typed:
   `InvalidArgument(Argument)`, `NotConnected(Protocol)`, `NotListed(Command)`,
   `CommandFailed { send_error, handler_status }`. `Error` and `Argument` are
   `#[non_exhaustive]`.
2. `Error` has `is_*` helpers for the questions a caller asks: `is_closed`, `is_refused`,
   `is_network_down`, `is_timeout`, `is_not_reading`, `is_transient`, `is_auth`,
   `is_other_device`, `is_rejected`, `is_too_large`, `is_not_sent`, and `mrp_device_code` for MRP
   device codes.
3. Eight helpers look through failed pairing steps (`Error::root_cause`), so a pairing error
   gives the answer of its cause: `is_closed`, `is_refused`, `is_network_down`, `is_timeout`,
   `is_not_reading`, `is_transient`, `is_auth` and `is_other_device`. `is_rejected`,
   `is_too_large`, `is_not_sent` and `mrp_device_code` do not.
4. The error text stays for people. Code must not depend on it.

Reason: commit `92872ec`: "Callers had to match these errors by text, which can change without
notice." Commit `12c7d45` added `NotListed`, because callers could not tell a command that the
app does not list from a value that is not valid. Commit `681a407` added `mrp_device_code` so a
caller can tell MRP device errors apart "without a match on the error text". The other helpers
came in these commits: `is_auth` in `5aff910`, `is_refused` in `32215a5`, `is_rejected` and
`is_too_large` in `469817b`, `is_closed`, `is_other_device` and `is_not_sent` in `71e026d`,
`is_timeout` and `is_network_down` in `af64a2b`, `is_transient` in `5fca6a8`, and
`is_not_reading` in `7e25a27`. `3c208d9` made `root_cause` public.

## Consequences

- A caller can handle errors with `match` and the helpers, and its code keeps working when an
  error text changes.
- A new variant needs a choice in each helper. `is_transient` lists every variant, so the
  compiler asks for that choice.
- Changing the meaning of a helper is a breaking change for callers, even when no signature
  changes.
