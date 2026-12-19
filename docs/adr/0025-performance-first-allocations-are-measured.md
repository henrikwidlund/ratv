# ADR 0025 — Performance first; allocations are measured

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted                                               |
| **Supersedes** | — (none)                                               |
| **Date**       | 2026-12-19                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0022](0022-now-playing-is-mrp-with-companion-merged.md), `mrp-now-playing`, `merged-now-playing`, `quality-gates`, `build-features-and-platforms`, [change](../../openspec/changes/archive/2026-12-19-now-playing/), [README.md](../../README.md), [Cargo.toml](../../Cargo.toml), `b23d40b`, `98cdd67`, `80a4340`, `cc624f1`, `52dc444`, `fdf9c69` |

## Context

The library runs on ARM Linux boards as well as on desktops (`README.md`, "Supported devices";
the `embedded` profile in `Cargo.toml`). Each now playing or volume message that the device sends
runs the parsers. Each such MRP message also runs the MRP state, and each now playing change also
runs the merge.

## Decision

Performance and few allocations come first:

- Hot paths avoid copies and allocations. Examples: the merge sets its few fields in place while MRP
  is the base, except after an empty value, so a Companion change does not copy the whole value
  (`b23d40b` for the merge in place, `fdf9c69` for the exception; `Fields` in
  `crates/ratv/src/now_playing.rs`); volume changes are tracked without a copy (`b23d40b`); stored
  MRP items and commands do not keep the receive buffer (`98cdd67`, `80a4340`); the OPACK and
  AirPlay receive paths allocate less (`cc624f1`).
- Allocation tests (`crates/*/tests/allocations.rs` with `allocation-counter`, and unit tests
  such as `update_allocations`) measure the hot paths and fail when a change adds allocations.
- In the allocation tests of the now playing merge, the Companion message dispatch and the MRP
  now playing state, each measured call also asserts its effect, with a value that differs from
  the value before the call, or, for a call that must change nothing, that nothing changed. The
  other allocation tests check only the number of allocations.
- Benches use `criterion` (`crates/*/benches`). Release builds use LTO and one codegen unit
  (`Cargo.toml`, `[profile.release]`).

Reason for the priority: this is a decision of the maintainer.

Reason for the effect assert: `52dc444` says "Each measured call also checks its effect, so a
skipped code path fails the test."

Reason for the value that differs: this is a decision of the maintainer.

Reason (reconstructed) for the priority: the library must run well on small ARM hosts, and
each update from the device runs the hot paths. Copies and allocations there cost time and
memory on each update, and without a test a later change can add allocations that no one sees.

## Consequences

- A change on a hot path lists its allocation test, and a design that costs allocations must
  say why.
- Some code is less simple: values are set in place, buffers are kept between calls, and stored
  data is stripped.
- For the now playing tests, an upper bound alone is not enough; they must also check the effect.
