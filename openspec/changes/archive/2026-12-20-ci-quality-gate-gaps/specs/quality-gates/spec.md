# Spec Delta

## ADDED Requirements

### Requirement: Docs build as on docs.rs
CI SHALL build the docs of the workspace as docs.rs does: with the nightly toolchain, all features
and `--cfg docsrs`, without `-D warnings`. The job SHALL run on each push to `main` and each pull
request, in parallel to the other jobs.

#### Scenario: Nightly drops a feature gate
- **WHEN** a new nightly no longer accepts a feature gate that the `docsrs` cfg turns on
- **THEN** the docs.rs job of the next pull request fails, before a release reaches docs.rs

### Requirement: Weekly check for a new OpenSpec release
Once a week and on a manual run, the OpenSpec version workflow SHALL fail when npm has a newer
OpenSpec release than the pinned version, and SHALL list the steps to adopt it in the job
summary. Runs for pull requests and pushes SHALL NOT make this check, so a new release does not
fail an unrelated change.

#### Scenario: New OpenSpec release
- **WHEN** OpenSpec releases a version newer than the pinned one
- **THEN** the next weekly run fails and its job summary lists the steps to adopt the release

#### Scenario: Pull request after a release
- **WHEN** a pull request runs while a newer OpenSpec release exists
- **THEN** the OpenSpec checks of the pull request do not fail because of that release

### Requirement: The dns fuzz target reads every TXT value
The `dns` fuzz target SHALL call each `Device` method that reads a TXT value of a found device,
so the parsers of these values are fuzzed too.

#### Scenario: AirPlay features value
- **WHEN** the `dns` target finds a device with an AirPlay `features` TXT value
- **THEN** it calls `Device::airplay_features`, which parses that value

## MODIFIED Requirements

### Requirement: Checks for each feature set
For each of the feature sets "" (none), `companion`, `mrp`, `discovery`, `companion,mrp`,
`companion,discovery`, `mrp,discovery`, `mrp,opus` and `companion,mrp,discovery`, CI SHALL run on
`ratv` with no default features: clippy with all targets, a check without dev-dependencies, the
doc tests, and the docs with `RUSTDOCFLAGS="-D warnings"`.

#### Scenario: Code unused under one feature
- **WHEN** a function is used only when `companion` is on but is built with `mrp` alone
- **THEN** the run for the feature set `mrp` fails with a dead code warning

#### Scenario: Doc link to another feature
- **WHEN** a doc comment of an `mrp` item links to an item of `companion`
- **THEN** the docs run for the feature set `mrp` fails

#### Scenario: Discovery with one protocol
- **WHEN** code that `discovery` and `mrp` turn on uses an item of `companion`
- **THEN** the run for the feature set `mrp,discovery` fails

### Requirement: Fuzz targets for the parsers
The fuzz crate SHALL have the twelve targets `opack`, `tlv8`, `bplist`, `http`, `companion`,
`mrp`, `dns`, `txt`, `credentials`, `archive`, `datastream` and `hap`. A change to a parser SHALL
come with a fuzz target that calls the changed code. The targets `companion`, `datastream` and
`http` SHALL also feed the input in chunks of changing size and compare the result with a decode
in one piece.

#### Scenario: New parser
- **WHEN** a pull request adds a parser for a new message type
- **THEN** it adds a fuzz target and its entry in the fuzz manifest

### Requirement: SonarQube scan scope
The SonarQube scan SHALL run on pushes to `main` and on pull requests from the same repository,
not for Dependabot. It SHALL exclude the generated MRP code (`generated.rs` and `payloads.rs`), the
`.proto` files, test data, the fuzz crate, the tools and build output.

#### Scenario: Pull request from a fork
- **WHEN** a pull request comes from a fork
- **THEN** the SonarQube job is skipped, because the fork gets no secrets
