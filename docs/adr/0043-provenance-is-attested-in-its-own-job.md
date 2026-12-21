# ADR 0043 — Provenance is attested in its own job

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted, supersedes part of ADR-0031                            |
| **Supersedes** | [ADR 0031](0031-releases-come-from-tags.md), only the consequence that the first version has no provenance attestation |
| **Date**       | 2026-12-21                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0031](0031-releases-come-from-tags.md), `release-and-licensing`, [release.yml](../../.github/workflows/release.yml), [CONTRIBUTING.md](../../CONTRIBUTING.md) |

## Context

The `publish` job of `release.yml` had the permissions `id-token: write` and
`attestations: write`. It ran the third-party action `rust-lang/crates-io-auth-action` and,
in the same job, `actions/attest`. So that action could write attestations to the repository,
and it could change the local `.crate` files before they were attested. The publish job needs
`id-token: write` for crates.io trusted publishing.

The attested files were the local `.crate` files that `cargo publish` kept, after a check
against the crates.io checksum. A run that was started again attested only the crates that it
published itself.

## Decision

- A job that runs `actions/attest` runs no third-party action. The job `attest` has
  `id-token: write` and `attestations: write` and runs only shell steps and `actions/attest`.
- The `publish` job keeps `id-token: write` for trusted publishing and has no
  `attestations: write`.
- The `attest` job runs after `publish` succeeds. It downloads the `.crate` file of every
  published crate of the tag version from crates.io, checks it against the checksum of the
  crates.io API, and attests it. So the attested files are the files on crates.io.

Reason: a maintainer choice of 2026-12-21. A third-party action must not be able to write
attestations to the repository or change the files that are attested. Attesting every crate of the version matches the release workflow
of the maintainer's other library, and a run that is started again attests the crates that an
earlier run published.

## Consequences

- Only a tag run proves that the workflow works.
- The publish job can still get an OIDC token, so the third-party action in it could still sign
  a bundle that names this workflow outside the repository. This is accepted for trusted
  publishing.
- The first version, published by hand, gets an attestation when its tag run succeeds. The
  attestation names the workflow run, which did not upload those files.
- A run that is started again attests all crates of the version again.
- When the publish job fails, no crate is attested until a run succeeds.
