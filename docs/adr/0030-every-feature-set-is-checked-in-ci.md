# ADR 0030 — Every feature set is checked in CI

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted                                                         |
| **Supersedes** | — (none)                                                         |
| **Date**       | 2026-12-19                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0001](0001-adopt-openspec.md), [ADR 0026](0026-pure-rust-edition-2024-msrv-1-100.md), [ADR 0027](0027-strict-workspace-lints.md), `quality-gates`, [change](../../openspec/changes/archive/2026-12-19-build-and-quality/), [ci.yml](../../.github/workflows/ci.yml), `fa999e8`, `4fdedbf`, `1624d94`, `29cd820` |

## Context

Hosts build `ratv` with one protocol, with both, with or without discovery, and with `opus`. Code
that builds with all features can fail with fewer. Before `fa999e8`, the crate doc example used
`ratv::companion` and did not build without that feature. `fa999e8` gated it and added the
per-feature doc tests.

## Decision

- For each feature set "", `companion`, `mrp`, `discovery`, `companion,mrp`, `mrp,opus` and
  `companion,mrp,discovery`, CI runs on `ratv` with no default features: clippy with all
  targets, `cargo check` without dev-dependencies, the doc tests and the docs with warnings as
  errors.
- CI also runs clippy, the tests and the docs of the workspace with all features, and the tests
  of `ratv` with the default features.
- Line coverage must be at least 90 %, without the generated MRP module and the tools.
- Every job of every workflow has a time limit: 30 minutes, 45 for coverage, 60 for the weekly
  fuzz run, 10 for the OpenSpec checks (the `openspec` job in `ci.yml` and the OpenSpec version
  workflow).
- CI validates the open changes and the living specs with the pinned OpenSpec CLI and `--strict`,
  as [ADR 0001](0001-adopt-openspec.md) describes.
- CONTRIBUTING lists the same commands, so a contributor can run them before a push.

Reason: `fa999e8` says the doc tests run for each feature setup "so this is found early". `4fdedbf`
adds a check of each feature set without dev-dependencies, which "turn on more tokio and ratv-hap
features" (comment in `ci.yml`). The comment on the per-feature `cargo doc` run says that doc links
to items of other features fail there. The time limits stop a job that hangs at the limit, not at
the GitHub default of 6 hours (`1624d94`, `29cd820`, comments in the workflows).

Reason for the check without dev-dependencies: the features that dev-dependencies turn on can hide a
feature that a library crate needs but does not turn on. The maintainer chose the check on
2026-11-28, because a dev-dependency on tokio with all features hides missing tokio features in the
clippy loop; it was ported from rusty-denon.

Reason (reconstructed) for the 90 % limit: no source writes it down. The most likely reason is
to keep the tests against the fake devices complete as the code grows.

## Consequences

- A new feature or a new feature combination that hosts use must be added to the loop in
  `ci.yml` and in CONTRIBUTING.
- The lint job runs clippy, check, the doc tests and the docs once for each of the seven feature
  sets.
- `companion,discovery`, `mrp,discovery` and `sensitive-logs` with fewer features are not in the
  loop.
