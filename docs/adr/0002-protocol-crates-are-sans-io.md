# ADR 0002 — The protocol crates are sans-IO; only `ratv` runs them with Tokio

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0003](0003-one-crate-per-protocol-layer.md), [ADR 0006](0006-parsers-are-fuzzed.md), `wire-codecs`, `hap-pairing`, `device-discovery`, [change](../../openspec/changes/archive/2026-12-19-codecs-pairing-discovery/), [docs/ARCHITECTURE.md](../ARCHITECTURE.md), `42ed0d8` |

## Context

The library speaks four protocols to an Apple TV: mDNS, HAP pairing, Companion and MRP over
AirPlay 2. Each protocol has a wire format and a state machine. Each also needs sockets, time
limits and a task that reads and writes. These two parts can live in one place, or the wire and
state part can be kept free of I/O.

The code has kept them apart since the first commit (`42ed0d8`). `docs/ARCHITECTURE.md`
"Components" says: "The protocol crates do no I/O. They take bytes and return bytes. The `ratv`
crate runs them with tokio." The module docs of `ratv-hap`, `ratv-companion`, `ratv-airplay`,
`ratv-mrp` and `ratv-discovery` call each crate sans-IO.

## Decision

**The protocol crates (`ratv-codec`, `ratv-hap`, `ratv-companion`, `ratv-airplay`, `ratv-mrp`,
`ratv-discovery`) do no I/O.** They take received bytes and return bytes to send, decoded values
and events. They open no sockets, start no tasks and read no clock: a function that needs the
time takes it as an argument (for example `ratv_mrp::position` and `NowPlaying::position` take
`now`). They do not depend on Tokio.

**One crate, `ratv`, runs them.** It owns the sockets, the background tasks, the time limits and
the public async API.

Reason (reconstructed): the reason is not written down. The most likely reasons, based on the
test and fuzz setup in the repository: code without I/O can be tested with plain byte inputs and
fuzzed without sockets (`fuzz/fuzz_targets` calls the protocol crates directly), and it can be
used with another runtime or transport.

## Consequences

- Parsers and state machines are tested with unit tests, property tests and fuzz targets that
  need no network and no runtime.
- The fake devices in `crates/ratv/tests/support/` use the same protocol crates on the device
  side.
- All rules for time limits, close and reconnect live in one crate, `ratv`.
- A protocol crate cannot wait for anything. A caller must drive it, and must pass the time where
  a value depends on it.
