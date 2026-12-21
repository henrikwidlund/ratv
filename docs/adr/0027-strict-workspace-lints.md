# ADR 0027 — Strict workspace lints

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted                                                         |
| **Supersedes** | — (none)                                                         |
| **Date**       | 2026-12-19                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0005](0005-data-from-the-device-is-untrusted-and-bounded.md), [ADR 0008](0008-every-socket-operation-has-a-time-limit.md), [ADR 0030](0030-every-feature-set-is-checked-in-ci.md), `quality-gates`, [change](../../openspec/changes/archive/2026-12-19-build-and-quality/), `42ed0d8`, `5c33e1e`, `3867c1e`, `5c1563d` |

## Context

The code must not panic because of what a device sends
([ADR 0005](0005-data-from-the-device-is-untrusted-and-bounded.md)). The lint table in the root
`Cargo.toml` is there since the first commits (`42ed0d8`, `5c1563d`) and was extended in
`5c33e1e` ("Add unwrap, identifier and socket method lints"). `3867c1e` made `tools/proto-gen`
use the same lints. CI runs with `RUSTFLAGS="-D warnings"`, so each warning fails CI.

## Decision

- All crates of the workspace (the seven library crates and `proto-gen`) inherit
  `[workspace.lints]`. The fuzz crate is its own workspace and has no `[lints]`.
- Forbidden: `unsafe_code` and `non_ascii_idents`.
- Warn (an error in CI): `missing_docs`, `unreachable_pub`, `rust_2018_idioms`,
  `unused_qualifications`, the clippy groups `pedantic`, `nursery` and `cargo`, and
  `unwrap_used`, `dbg_macro`, `todo`, `unimplemented`, `unreachable` and `exit`.
- `unwrap` is allowed in tests (`clippy.toml`).
- A lint is allowed for the workspace only in the root `Cargo.toml`, with a comment that gives the
  reason where the name does not make it clear. Recorded reasons there: `redundant_pub_crate`:
  conflicts with `unreachable_pub`; `suboptimal_flops`: `mul_add` is slow on CPUs without FMA, for
  example ARMv7; `multiple_crate_versions`: duplicate crate versions come from dependencies;
  `significant_drop_tightening`: reports guards that are already dropped at the end of their block;
  `missing_panics_doc`: `expect` is used only for invariants that cannot fail.

Reason (reconstructed) for the strict lint set: no source writes it down. The most likely reason
is that lints find many problems before review, for example an `unwrap` that can panic on data
from a device, or a public item with no docs.

Reason (reconstructed) for `forbid(unsafe_code)`: no source writes it down. The most likely
reason is that a library that parses data from the network is safer without `unsafe`, and that
its dependencies already give the low-level parts. `forbid` and not `deny`, so that no module can
turn it off.

Reason for `forbid(non_ascii_idents)`: the lint set of the drivers has it, and the maintainer
adopted it on 2026-12-02 so that the lint sets match (`5c33e1e`).

Reason (reconstructed) for `forbid(non_ascii_idents)`, also: it keeps names readable and stops
names that look like other names.

## Consequences

- A new lint warning in any crate fails CI.
- Code that needs `unsafe` cannot be added without a new ADR that supersedes this one.
- The direct socket calls are blocked by `clippy.toml` as [ADR 0008](0008-every-socket-operation-has-a-time-limit.md)
  describes.
