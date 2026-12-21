# ADR 0037 — Performance first; every allocation test checks the effect

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted, supersedes ADR-0025                          |
| **Supersedes** | [ADR 0025](0025-performance-first-allocations-are-measured.md) |
| **Date**       | 2026-12-20                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0022](0022-now-playing-is-mrp-with-companion-merged.md), `mrp-now-playing`, `merged-now-playing`, `quality-gates`, `build-features-and-platforms`, OpenSpec change `small-gaps-batch`, [README.md](../../README.md), [Cargo.toml](../../Cargo.toml) |

## Context

ADR 0025 puts performance and few allocations first and measures the hot paths with allocation
tests. Only the tests of the now playing merge, the Companion message dispatch and the MRP now
playing state had to check the effect of each measured call. The other allocation tests checked
only the number of allocations, so a change that skips the work of a call, for example a decode
that returns early, made such a test pass with fewer allocations.

## Decision

Performance and few allocations come first:

- Hot paths avoid copies and allocations. Examples: the merge sets its few fields in place while MRP
  is the base, except after an empty value, so a Companion change does not copy the whole value
  (`Fields` in `crates/ratv/src/now_playing.rs`); volume changes are tracked without a copy; stored
  MRP items and commands do not keep the receive buffer; the OPACK and AirPlay receive paths
  allocate less; MRP Siri packets reuse one buffer and one voice message.
- Allocation tests (`crates/*/tests/allocations.rs` with `allocation-counter`, and tests such as
  `update_allocations` and `siri_pcm_allocations`) measure the hot paths and fail when a change
  adds allocations.
- In every allocation test, each measured call also asserts its effect, with a value that differs
  from the value before the call, or, for a call that must change nothing, that nothing changed.
- Benches use `criterion` (`crates/*/benches`). Release builds use LTO and one codegen unit
  (`Cargo.toml`, `[profile.release]`).

Reason for the priority: this is a decision of the maintainer. `cc624f1` (2026-11-25) added the
allocation tests of the protocol crates. On 2026-11-28 the maintainer chose to add more allocation
tests, as both drivers have them; `52dc444` added them for the now playing updates.

Reason (reconstructed) for the priority, also: the library must run well on small ARM hosts, and
copies and allocations on the hot paths cost time and memory on each update. Each update from the
device runs the hot paths, and without a test a later change can add allocations that no one sees.

Reason for the effect assert in every test: a count alone also passes when a change skips a code
path. The value that differs shows that the call did its work and did not keep an old result.

Alternatives considered:

- **Effect asserts only in the now playing tests (ADR 0025).** Rejected: the codec and protocol
  tests can pass in the same way when a call skips its work.

## Consequences

- A change on a hot path lists its allocation test, and a design that costs allocations must
  say why.
- Some code is less simple: values are set in place, buffers and messages are kept between calls,
  and stored data is stripped.
- A new allocation test needs an assert of the effect of each measured call, and a value before
  the call that differs from the expected result.
