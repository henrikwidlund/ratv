# release-and-licensing Specification

## Purpose

Defines how a version of the crates is published and what each package ships: the tag release
workflow, the license files, the license and source rules for dependencies, the security audit,
the lock file updates and the security policy.

## Requirements

### Requirement: One version for all published crates
The seven library crates SHALL share one version, the workspace version, and each path
dependency between them SHALL name that version. The crates `proto-gen` and `ratv-fuzz` SHALL
NOT be published.

#### Scenario: Version bump
- **WHEN** a maintainer prepares version `X.Y.Z`
- **THEN** the workspace version and the version of each path dependency in the root manifest are `X.Y.Z`

### Requirement: Git dependency until the first release
Until the first version is on crates.io, the README SHALL tell users to depend on the git
repository. The first release SHALL replace that with the crates.io version in the same change.

#### Scenario: Install before the first release
- **WHEN** a user reads the "Install" section of the README before the first release
- **THEN** it shows `ratv` as a git dependency on the repository

### Requirement: Only a version tag on main publishes
The release workflow SHALL publish only for a pushed tag that matches `v` followed by a
`X.Y.Z` version, with an optional suffix. It SHALL fail before any publish when the tag commit
is not on `main`.

#### Scenario: Tag on a branch commit
- **WHEN** a maintainer pushes the tag `v0.2.0` on a commit that is not on `main`
- **THEN** the check job fails with "The tag commit is not on main" and nothing is published

### Requirement: CI must have passed for the tag commit
The release workflow SHALL fail before any publish unless a CI run of a push to `main` with the
tag commit as its head passed. A CI run that is not done SHALL count as not passed.

#### Scenario: CI still running
- **WHEN** a tag is pushed while CI for its commit still runs
- **THEN** the check job fails and asks to wait for CI and run the job again

### Requirement: Versions and changelog match the tag
The release workflow SHALL fail before any publish when the version of a publishable crate
differs from the tag without its `v`, when a path dependency does not require
`^<version>`, or when `CHANGELOG.md` has no section `## [<version>]` or only an empty one.

#### Scenario: Missing changelog section
- **WHEN** the tag is `v0.2.0` and `CHANGELOG.md` has no `## [0.2.0]` section
- **THEN** the check job fails with "CHANGELOG.md has no section, or an empty section, for 0.2.0"

### Requirement: Build check without a token
Before it publishes, the release workflow SHALL run `cargo publish --workspace --dry-run
--locked` with no registry token. The publish step SHALL use `--no-verify`, so that no build
code runs while the token is set.

#### Scenario: A crate that does not package
- **WHEN** a crate fails to build from its package
- **THEN** the dry run in the check job fails and the publish job does not run

### Requirement: Publish with trusted publishing
The publish job SHALL get its crates.io token from trusted publishing in the GitHub environment
`release`, and SHALL publish the crates in dependency order with `--locked`. Trusted publishing
works only for a crate that is already on crates.io. So the first version of each crate is
published by hand, outside the workflow, as CONTRIBUTING ("Setup for the first release")
describes.

#### Scenario: Normal release
- **WHEN** all checks of a tag run pass and no crate of that version is on crates.io
- **THEN** the publish job gets a short-lived token and publishes all seven crates

#### Scenario: First release
- **WHEN** the maintainer has published the first version of each crate by hand and pushes its tag
- **THEN** the publish job requests no token and publishes nothing, and the GitHub release is made

### Requirement: Crates already on crates.io are skipped
The publish job SHALL skip each crate whose version is already on crates.io. When all are
already there, it SHALL NOT request a token and SHALL NOT publish, and the GitHub release SHALL
still be made.

#### Scenario: Run started again
- **WHEN** a release run that failed after three crates is started again
- **THEN** those three crates are skipped and only the others are published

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

### Requirement: One release run at a time
All tag runs of the release workflow SHALL share one concurrency group, and a run that publishes
SHALL never be canceled by a newer run. GitHub keeps only one waiting run per group, so a newer
waiting run cancels an older waiting run. A maintainer should push one tag at a time and start a
canceled tag run again.

#### Scenario: Two tags pushed
- **WHEN** a second tag is pushed while a release run publishes
- **THEN** the second run waits until the first ends

#### Scenario: Third tag pushed
- **WHEN** a third tag is pushed while one release run publishes and a second one waits
- **THEN** the waiting second run is canceled and the third run waits
- **AND** the second tag is released only when the maintainer starts its run again

### Requirement: Publish dry run on pull requests
A pull request that changes the crates, the root `Cargo.toml` or `Cargo.lock`, `README.md` or the
release workflow SHALL run `cargo publish --workspace --dry-run --locked` and SHALL NOT publish.

#### Scenario: Pull request
- **WHEN** a pull request changes a file under `crates/`
- **THEN** the release workflow runs only the dry run job

### Requirement: Each crate ships its license files
Each of the seven library crates SHALL declare `MIT OR Apache-2.0` and SHALL ship
`LICENSE-MIT` and `LICENSE-APACHE` in its package.

#### Scenario: Package content
- **WHEN** a user downloads any `ratv` crate from crates.io
- **THEN** the package holds both license files

### Requirement: ratv-mrp ships the bunatv license
`ratv-mrp` SHALL ship the MIT license of bunatv unchanged as `LICENSE-MIT-bunatv`. Its README
SHALL say that this license applies to the `.proto` files and to the code made from them,
whichever license a user chooses.

#### Scenario: License scan
- **WHEN** a program that uses `ratv` lists third-party licenses from the crate packages
- **THEN** it finds the bunatv license in the `ratv-mrp` package

### Requirement: Dependency licenses from an allow list
`cargo deny` SHALL accept only dependencies under MIT, Apache-2.0, Apache-2.0 WITH
LLVM-exception, BSD-3-Clause, Unicode-3.0 or Zlib, checked with all features and a license
confidence of at least 0.8. NCSA SHALL be accepted only for `libfuzzer-sys`, which only the
unpublished fuzz crate uses.

#### Scenario: GPL dependency
- **WHEN** a change adds a dependency under GPL-3.0
- **THEN** `cargo deny check` fails

### Requirement: Dependencies only from crates.io
`cargo deny` SHALL reject a dependency from a registry other than crates.io and any git
dependency.

#### Scenario: Git dependency
- **WHEN** a change adds a dependency from a git repository
- **THEN** `cargo deny check` fails

### Requirement: Security audit of both lock files
The audit workflow SHALL run `cargo audit` on `Cargo.lock` and `fuzz/Cargo.lock`, and
`cargo deny check` for the workspace and for the fuzz crate. It SHALL run each day at 06:00 UTC,
on demand, and on pushes to `main` and pull requests that change a manifest, a lock file,
`deny.toml` or the workflow. Each check SHALL run also when one before it failed.

#### Scenario: Advisory in the fuzz lock file
- **WHEN** a crate in `fuzz/Cargo.lock` gets a security advisory
- **THEN** the next daily audit run fails and shows the results of all four checks

### Requirement: Dependency updates
Dependabot SHALL propose updates each day for the cargo dependencies of the workspace, for those
of the fuzz crate and for the GitHub Actions, and SHALL wait 14 days after a release of a
dependency before it proposes it.

#### Scenario: New dependency version
- **WHEN** a new version of a dependency is released
- **THEN** Dependabot proposes it after 14 days

### Requirement: One script updates both lock files
`scripts/update-locks.sh` SHALL run `cargo update` for `Cargo.lock` and for `fuzz/Cargo.lock`.
With no crates given, it SHALL update all crates in both. With crates given, each lock file SHALL
get only the crates it has, and a lock file with none of them SHALL NOT be updated.

#### Scenario: Crate only in the fuzz lock file
- **WHEN** a maintainer runs `scripts/update-locks.sh libfuzzer-sys`
- **THEN** only `fuzz/Cargo.lock` is updated

### Requirement: The lock script refuses bad input
`scripts/update-locks.sh` SHALL fail when a lock file is missing, when a crate is in no lock
file, when a name is empty, when `--precise` is given with other than one crate, when an option
value is missing or starts with `-`, and for an option it does not support.

#### Scenario: Unknown crate
- **WHEN** a maintainer runs `scripts/update-locks.sh no-such-crate`
- **THEN** the script prints "no-such-crate is in no lock file" and exits with an error

### Requirement: Security policy
Only the latest version SHALL get security fixes. A vulnerability SHALL be reported privately
through a GitHub security advisory, not as a public issue, and the reporter SHALL get an answer
within one week.

#### Scenario: Report
- **WHEN** a user finds a vulnerability
- **THEN** `SECURITY.md` points them to the private advisory form

### Requirement: Advisory and duplicate rules of cargo deny
`cargo deny` SHALL fail for a dependency with a vulnerability, unmaintained or unsound advisory,
unless `deny.toml` ignores that advisory by its id. A crate in more than one version SHALL give
only a warning. Wildcard version requirements SHALL be allowed. Crates with `publish = false`
SHALL NOT need a license from the allow list.

#### Scenario: Advisory
- **WHEN** a dependency in `Cargo.lock` gets a vulnerability advisory
- **THEN** `cargo deny check` fails

#### Scenario: Two versions of one crate
- **WHEN** two dependencies need different major versions of the same crate
- **THEN** `cargo deny check` warns and passes
