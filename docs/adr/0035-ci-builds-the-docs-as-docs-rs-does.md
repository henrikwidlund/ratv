# ADR 0035 — CI builds the docs as docs.rs does

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted                                                         |
| **Supersedes** | — (none)                                                         |
| **Date**       | 2026-12-20                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0034](0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md), [ADR 0031](0031-releases-come-from-tags.md), `quality-gates`, `build-features-and-platforms`, change `ci-quality-gate-gaps`, [ci.yml](../../.github/workflows/ci.yml) |

## Context

The crates `ratv`, `ratv-hap` and `ratv-mrp` build their docs on docs.rs with nightly and the
`docsrs` cfg, which turns on `doc_cfg`. CI builds the docs only with stable and without that cfg.
A nightly change to `doc_cfg` can break the docs.rs build, and this is found only after a release.

## Decision

- A separate CI job builds the docs of the workspace as docs.rs does: nightly, all features,
  `--cfg docsrs`, without `-D warnings`. It runs on each push to `main` and each pull request, in
  parallel to the other jobs, with a time limit of 30 minutes.
- The job has no cache: the cache key holds the `rustc` version, which changes each day on
  nightly.
- The release steps in CONTRIBUTING still build the docs this way before a tag, because docs.rs
  uses the nightly of the day it builds.

Reason: a break is found on the pull request that causes it, not on docs.rs after a release. A
separate job adds no wall time to the run.

Alternatives considered (maintainer choices of 2026-12-20):

- **Pin a nightly date now.** Rejected: it needs bumps by hand. A date is pinned only if a nightly
  break lasts.
- **`continue-on-error`.** Rejected: the job would never block, so it would also hide real doc
  breaks.
- **Run weekly and before a release only.** Rejected: fewer runner minutes, but a break is found
  later. The job runs on every pull request to catch a doc break before the merge.

## Consequences

- A new nightly can fail the job on a pull request that did not change the docs. A release needs
  a passed CI run, so the failure also blocks releases until the code is fixed or, for a bug in
  nightly, until nightly is fixed or the job pins an older nightly.
- Each run builds the dependencies without a cache, which costs runner minutes.
