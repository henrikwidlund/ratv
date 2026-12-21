# Proposal

## Why

The `publish` job of the release workflow can get an OIDC token (`id-token: write`) and may write
attestations (`attestations: write`). It runs the third-party action
`rust-lang/crates-io-auth-action` and then `actions/attest` in the same job. So that action could
write attestations to the repository, and it could change the local `.crate` files before they
are attested.

Also, a run that is started again attests only the crates that it published itself. Crates that
an earlier, failed run published get no attestation.

## What Changes

- The `publish` job keeps `id-token: write` for trusted publishing and loses
  `attestations: write`, the step that selects the local `.crate` files, and the attest step.
- New job `attest` after `check` and `publish`: it runs only shell steps and `actions/attest`. It
  downloads the `.crate` file of every published crate of the version from crates.io, checks it
  against the checksum of the crates.io API, and attests it.
- The `check` job gives the version and the names of the published crates as job outputs.
- New ADR 0043; it supersedes the consequence of ADR 0031 that the first version has no
  attestation.

Not a breaking change. No change to the library code. Users notice nothing, so no `CHANGELOG.md`
entry.

Protocol messages: none. No test with a real Apple TV: nothing on the wire changes.

No new dependencies. No new action.

## Capabilities

### New Capabilities

### Modified Capabilities

- `release-and-licensing`: the attestation runs in its own job and covers every crate of the
  version; the example of a failed publish job names a step that exists.

## Impact

- CI: `.github/workflows/release.yml`.
- Docs: `CONTRIBUTING.md` ("Release" and the first release steps), new ADR 0043,
  `docs/adr/README.md`.
- Only a tag run shows that the workflow works.
