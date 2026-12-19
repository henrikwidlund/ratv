# ADR 0029 — Ship the bunatv license with ratv-mrp

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted                                                         |
| **Supersedes** | — (none)                                                         |
| **Date**       | 2026-12-19                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0013](0013-mrp-code-is-generated-and-committed.md), [ADR 0028](0028-dual-license-mit-or-apache-2-0.md), `release-and-licensing`, [change](../../openspec/changes/archive/2026-12-19-build-and-quality/), `eb855fe` |

## Context

`ratv-mrp` contains the `.proto` files of bunatv, which is under the MIT license, and Rust code
generated from them. A program that uses `ratv` must list the licenses of the code it ships.

## Decision

`ratv-mrp` ships the LICENSE file of bunatv unchanged as `LICENSE-MIT-bunatv` (from bunatv
commit `e885a67`). The `ratv-mrp` README and the `ratv` README "Credits" section point to it, and
the `ratv-mrp` README says that this license applies to the `.proto` files and to the code made
from them, whichever license a user chooses for the crate.

Reason: `eb855fe` says that programs that use `ratv` list third-party licenses with
`cargo-about`, "which only finds license files in the crate package". So a link in the README is
not enough.

## Consequences

- License tools of programs that use `ratv` find the bunatv license.
- When more code from another project is copied into a crate, its license file goes into that
  crate package in the same way.
- The file must stay unchanged (CONTRIBUTING: "DON'T change license files or headers").
