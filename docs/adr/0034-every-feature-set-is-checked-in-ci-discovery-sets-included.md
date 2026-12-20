# ADR 0034 — Every feature set is checked in CI, discovery sets included

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted, supersedes ADR 0030                                    |
| **Supersedes** | [ADR 0030](0030-every-feature-set-is-checked-in-ci.md)           |
| **Date**       | 2026-12-20                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0001](0001-adopt-openspec.md), [ADR 0026](0026-pure-rust-edition-2024-msrv-1-100.md), [ADR 0027](0027-strict-workspace-lints.md), [ADR 0035](0035-ci-builds-the-docs-as-docs-rs-does.md), `quality-gates`, change `ci-quality-gate-gaps`, [ci.yml](../../.github/workflows/ci.yml) |

## Context

ADR 0030 checks seven feature sets of `ratv` in CI. Its consequences name the gaps:
`companion,discovery` and `mrp,discovery` are not in the loop. A host that scans for devices and
uses one protocol builds one of these sets. Each set turns on its own mix of optional
dependencies and their features, so a missing feature or dead code in one of them is found by
no job.

## Decision

- For each feature set "", `companion`, `mrp`, `discovery`, `companion,mrp`,
  `companion,discovery`, `mrp,discovery`, `mrp,opus` and `companion,mrp,discovery`, CI runs on
  `ratv` with no default features: clippy with all targets, `cargo check` without
  dev-dependencies, the doc tests and the docs with warnings as errors.
- CI also runs clippy, the tests and the docs of the workspace with all features, and the tests
  of `ratv` with the default features.
- Line coverage must be at least 90 %, without the generated MRP module and the tools.
- Every job of every workflow has a time limit: 30 minutes, 45 for coverage, 60 for the weekly
  fuzz run, 10 for the OpenSpec checks (the `openspec` job in `ci.yml` and the OpenSpec version
  workflow).
- CI validates the open changes and the living specs with the pinned OpenSpec CLI and `--strict`,
  as [ADR 0001](0001-adopt-openspec.md) describes.
- CONTRIBUTING lists the same commands, so a contributor can run them before a push.

The reasons of ADR 0030 still hold. The two new feature sets close the gap that ADR 0030 names.

## Consequences

- A new feature or a new feature combination that hosts use must be added to the loop in
  `ci.yml` and in CONTRIBUTING.
- The lint job runs clippy, check, the doc tests and the docs once for each of the nine feature
  sets.
- `sensitive-logs` with fewer features is not in the loop.
