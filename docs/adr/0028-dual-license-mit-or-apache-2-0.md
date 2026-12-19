# ADR 0028 — Dual license MIT or Apache-2.0, and allowed dependency licenses

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted                                                         |
| **Supersedes** | — (none)                                                         |
| **Date**       | 2026-12-19                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0029](0029-ship-the-bunatv-license-with-ratv-mrp.md), `release-and-licensing`, [change](../../openspec/changes/archive/2026-12-19-build-and-quality/), [deny.toml](../../deny.toml), `42ed0d8`, `790aa13`, `aeb79a9` |

## Context

The workspace license `MIT OR Apache-2.0` and the license files in the repository root are there
since the first commit (`42ed0d8`). `790aa13` ("Add crate metadata and license files for
publishing") added the license files to each crate. `deny.toml` checks the licenses and sources
of all dependencies, and CONTRIBUTING says "DON'T change license files or headers".

## Decision

- Every library crate is licensed `MIT OR Apache-2.0`, set once in `[workspace.package]`, and ships
  `LICENSE-MIT` and `LICENSE-APACHE`.
- A dependency must have a license from the allow list in `deny.toml`: MIT, Apache-2.0,
  Apache-2.0 WITH LLVM-exception, BSD-3-Clause, Unicode-3.0 or Zlib. The one exception is NCSA
  for `libfuzzer-sys`, which only the unpublished fuzz crate uses (`deny.toml`, `aeb79a9`).
- Dependencies come only from crates.io. Other registries and git sources are rejected.
- `cargo deny` checks these rules for the workspace and for the fuzz crate.

Reason (reconstructed): no source writes the reason down. The most likely reason is that
"MIT OR Apache-2.0" is the common license of Rust crates, so that apps and drivers under many
licenses can use the library, and that the allow list keeps every dependency compatible with it.

## Consequences

- A new dependency under another license needs a change to `deny.toml` and a new ADR.
- When code from another project is copied into a crate, the license file of that project ships in
  the crate package, as [ADR 0029](0029-ship-the-bunatv-license-with-ratv-mrp.md) does for bunatv.
