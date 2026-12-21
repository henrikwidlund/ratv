# ADR 0031 — Releases come from tags; git only until the first release

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted                                                         |
| **Supersedes** | — (none)                                                         |
| **Date**       | 2026-12-19                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0030](0030-every-feature-set-is-checked-in-ci.md), `release-and-licensing`, [change](../../openspec/changes/archive/2026-12-19-build-and-quality/), [release.yml](../../.github/workflows/release.yml), [CONTRIBUTING.md](../../CONTRIBUTING.md), `fc0e0b3`, `b238b14`, `0177582` |

## Context

The seven crates are published together and depend on each other by version. CONTRIBUTING
("Release") and `b238b14` say that no build code may run while the registry token is set. The tag
workflow was added in `fc0e0b3`; it already skipped the crates that are on crates.io in a run
that is started again. `b238b14` found that the tag run published with `--no-verify` while
nothing in the tag run built the packaged crates. `0177582` made the release need a passed CI run
for the tag commit.

No version is on crates.io yet. The README "Install" section tells users to depend on the git
repository.

## Decision

- A release is a pushed `vX.Y.Z` tag, with an optional suffix (for example `v1.2.3`, or
  `v1.2.3-beta.1` for a pre-release), on a commit of `main` for which a CI run of the push to
  `main` passed.
- The workflow checks the crate versions, the path dependency versions and the `CHANGELOG.md`
  section, and runs `cargo publish --workspace --dry-run --locked` without a token.
- It publishes with crates.io trusted publishing and `--no-verify`, skips crates already on
  crates.io, attests the build provenance of the published `.crate` files, and creates a GitHub
  release with the changelog section.
- Until the first release, the crates stay git only: users depend on the git repository, and
  the lock file of the host pins the commit. The first release is done by hand as CONTRIBUTING
  describes, because trusted publishing works only for crates that are already on crates.io.

Reason: `b238b14` and the workflow comments: no build code may run while the token is set, so
the build check runs in a job without the token, and the publish does not build.

Reason for the CI check (`0177582`, a maintainer choice of 2026-12-04): the dry run builds the
crates but runs no tests, and `main` has no branch protection. Without the check, a commit with
failed CI could be published.

Reason for the git-only state: no crates.io release is planned. On 2026-12-04 the maintainer chose
to stay git-only: "No crates.io release planned. Drivers keep git rev pin."

Reason (reconstructed) for trusted publishing: no source writes it down. The most likely reason
is that a short-lived token from the workflow needs no stored registry secret.

## Consequences

- Push one tag at a time. GitHub keeps only one waiting run per group, so a newer waiting run
  cancels an older one; a canceled tag run is started again by hand.
- A pull request that changes the crates gets a publish dry run, so packaging errors show before
  the merge.
- The first version has no provenance attestation.
- Until the first release there is no version that a host can depend on by number. A change that
  breaks the API reaches a host only when the host updates its lock file or revision.
