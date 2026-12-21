# Spec Delta

## MODIFIED Requirements

### Requirement: Published packages are attested
After a successful publish job, the workflow SHALL attest the build provenance of the `.crate`
file of each published crate of the version, as downloaded from crates.io, in a job of its own.
Each file SHALL have the SHA-256 checksum that the crates.io API gives, or the job SHALL fail.
The job SHALL run no action other than `actions/attest`. The publish job SHALL NOT have the
`attestations: write` permission.

#### Scenario: Attestation
- **WHEN** a tag run publishes the crates of version 1.2.3
- **THEN** the attest job downloads the seven `.crate` files of 1.2.3 from crates.io and each gets a provenance attestation

#### Scenario: Run started again
- **WHEN** a run that failed after three crates is started again and publishes the other four
- **THEN** all seven crates get an attestation

#### Scenario: Checksum does not match
- **WHEN** a downloaded `.crate` file does not have the checksum of the crates.io API
- **THEN** the attest job fails and attests nothing

### Requirement: GitHub release from the changelog
After the publish job, the workflow SHALL create a GitHub release whose text is the
`CHANGELOG.md` section of the version, without its heading and link references. A tag with a
`-` in its name SHALL give a pre-release.

#### Scenario: Beta tag
- **WHEN** the tag `v0.2.0-beta.1` is released
- **THEN** the GitHub release is marked as a pre-release

#### Scenario: Publish job fails after a publish
- **WHEN** the publish job fails after crates were published, for example when the publish step stops after three crates
- **THEN** no GitHub release is made, and a new run skips the published crates and makes the release
