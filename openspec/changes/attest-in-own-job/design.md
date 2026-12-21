# Design

## Context

Current State Analysis at commit `7031a96`:

- The `publish` job (`.github/workflows/release.yml:154`) has `contents: read`,
  `id-token: write` and `attestations: write` (permissions at `release.yml:164`). It runs
  `rust-lang/crates-io-auth-action` (`release.yml:230`), `cargo publish`, a step that selects the
  local `.crate` files that match the crates.io checksum (`release.yml:249`), and
  `actions/attest` (`release.yml:292`).
- The selecting step skips the crates that the run excluded because they were on crates.io, so a
  run that is started again attests only the crates that it published.
- The `release` job (`release.yml:296`) needs `publish` only for its order. It takes the release
  notes from the artifact of the `check` job and uses no output of `publish`.
- The `check` job (`release.yml:58`) has no outputs. It computes the version from the tag in the
  step "Check crate versions" (`release.yml:100`).
- ADR 0031 says that the workflow attests the published `.crate` files, and, as a consequence,
  that the first version has no attestation. The requirement "Published packages are attested"
  in `release-and-licensing` describes the local files of the run.

## Goals / Non-Goals

**Goals:**
- No third-party action runs in a job that can write attestations.
- The attested files are the files on crates.io.

**Non-Goals:**
- Other jobs and workflows. The `publish` job still needs `id-token: write` for trusted
  publishing.
- A dry run of the attest job on pull requests.

## Decisions

- **Own job:** `attest` with `needs: [check, publish]`, `timeout-minutes: 30`, and the
  permissions `contents: read`, `id-token: write` and `attestations: write`. Its steps are one
  shell step and `actions/attest` at the pin the workflow uses today. No checkout. Alternative:
  keep one job and drop `attestations: write`. Rejected: `actions/attest` needs it.
- **Files from crates.io:** for each name in the `crates` output of `check`, download
  `https://static.crates.io/crates/<name>/<name>-<version>.crate`, read `.version.checksum` from
  `https://crates.io/api/v1/crates/<name>/<version>`, and run `sha256sum --check`. Any failure
  fails the job. crates.io can show a new version a few seconds late, so each `curl` tries again
  up to 5 times, also on a 404 (`--retry-all-errors`). Alternative: pass the local files as an
  artifact from `publish`. Rejected: the attested file would not be the file on crates.io, and a
  run that is started again has no files for the crates that an earlier run published.
- **Every crate of the version:** the maintainer chose to attest every published crate of the
  version in each run (2026-12-21), the same as the release workflow of the maintainer's other
  library. So the first version, published by hand, also gets an attestation, and a run that is
  started again attests all crates again. Alternative: attest only the crates that the run
  published (a `publish` output). Rejected by the maintainer.
- **Outputs of `check`:** the step "Check crate versions" writes `version` and `crates` (names
  with `publish` not `[]`, space separated) to `$GITHUB_OUTPUT`.
- **`release` job:** unchanged. It does not wait for `attest`, so a failed attestation does not
  block the GitHub release. A run that is started again attests again.
- **ADR:** ADR 0043 records the rule that a job that runs `actions/attest` runs no third-party
  action, and supersedes the consequence of ADR 0031 about the first version.

No public API change.

Bounds: each download try has a time limit of 120 s, each API call try 30 s, with up to 6 tries.
The job limit of 30 minutes, as for the other jobs, bounds the total.

## Risks / Trade-offs

- [The workflow runs only on a tag] → No pull request run checks the new job. Only a tag run
  shows that it works.
- [Attestation of files that the workflow did not upload] → The first version is published by
  hand, and its attestation names the tag run. The maintainer accepts this.
- [A failed publish job] → `attest` does not run, so no crate of that run is attested until a run
  succeeds.

## Migration Plan

Verification: a review of the workflow, and `npx -y @fission-ai/openspec@2.4.1 validate
attest-in-own-job --strict --no-interactive`. The first tag run shows the jobs `publish` and
`attest` and an attestation for each crate.
