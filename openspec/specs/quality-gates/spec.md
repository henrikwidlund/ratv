# quality-gates Specification

## Purpose

Defines the checks that every change must pass before it is merged, and the test rules that keep
those checks reliable: the CI jobs, the lints, the feature loop, generated code, fuzzing,
allocation tests, wait limits, the log check and the fake devices.

## Requirements

### Requirement: CI runs on every change with warnings as errors
The CI workflow SHALL run on each push to `main` and on each pull request, with
`RUSTFLAGS="-D warnings"`. A newer push to a pull request SHALL cancel the older run of that pull
request; runs on `main` SHALL NOT be canceled.

#### Scenario: Compiler warning
- **WHEN** a pull request adds code that gives a compiler or clippy warning
- **THEN** the CI run fails

### Requirement: Format, lint and docs job
The CI workflow SHALL check the format of the workspace, run clippy on the workspace with all
targets and all features, and build the docs of the workspace with all features and
`RUSTDOCFLAGS="-D warnings"`.

#### Scenario: Broken doc link
- **WHEN** a doc comment links to an item that does not exist
- **THEN** the docs step fails

### Requirement: Generated MRP code matches the proto files
The CI workflow SHALL run `proto-gen` and SHALL fail when the generated MRP message code in the
repository differs from its output. How the code is made is recorded in ADR 0013.

#### Scenario: Edited proto file
- **WHEN** a pull request changes a `.proto` file but not the generated code
- **THEN** the generated code step fails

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

### Requirement: Tests on four platforms
CI SHALL run the tests of the workspace with all features and `--no-fail-fast` on Linux x64,
Linux arm64, Windows x64 and Windows arm64. On Linux x64 it SHALL also run the tests of `ratv`
with the default features.

#### Scenario: Failure on one platform
- **WHEN** a test fails only on Windows arm64
- **THEN** the other platforms still run to the end and the CI run fails

### Requirement: Minimum Rust version and embedded build
CI SHALL check the workspace with all targets and all features using the Rust version in
`rust-version` of the root manifest. CI SHALL build `ratv` with the `embedded` profile for
`aarch64-unknown-linux-gnu`.

#### Scenario: Newer standard library function
- **WHEN** a change uses a standard library function that is newer than Rust 1.100
- **THEN** the minimum Rust version job fails

### Requirement: Fuzz crate checks
CI SHALL check the format of the fuzz crate and run clippy on it with all targets, on the stable
toolchain, without running the fuzz targets.

#### Scenario: Fuzz target does not compile
- **WHEN** a change to a protocol crate breaks a fuzz target
- **THEN** the fuzz crate job fails

### Requirement: Line coverage of at least 90 percent
CI SHALL measure the line coverage of the workspace tests with all features and SHALL fail when
it is below 90 %. The generated MRP message module and the tools SHALL NOT count.

#### Scenario: Untested code
- **WHEN** a change lowers the line coverage to 89 %
- **THEN** the coverage job fails

### Requirement: Each job has a time limit
Each CI job SHALL stop after 30 minutes, except the coverage job, which SHALL stop after 45 minutes,
and the OpenSpec job, which SHALL stop after 10 minutes. Each job of the release, audit and
SonarQube workflows SHALL stop after 30 minutes, the job of the OpenSpec version workflow
after 10 minutes, and the weekly fuzz job after 60 minutes.

#### Scenario: Hanging test
- **WHEN** a test hangs in the test job
- **THEN** the job fails after 30 minutes and not at the GitHub default of 6 hours

### Requirement: OpenSpec validation
CI SHALL validate the open changes and the living specs with the pinned version of the OpenSpec CLI
and `--strict`, and SHALL fail when one of them is not valid. ADR 0001 records the OpenSpec workflow
and the pinned version. CI SHALL also check on every pull request that every OpenSpec command
outside the archived changes names the pinned version. A separate workflow SHALL run the same check
for changes to the files that usually name the version, and once a week.

#### Scenario: Requirement without a scenario
- **WHEN** a pull request adds a requirement with no scenario to a spec
- **THEN** the OpenSpec job fails

#### Scenario: Command without a version
- **WHEN** a pull request adds an OpenSpec command that names no version to a doc
- **THEN** the OpenSpec job fails

### Requirement: Workspace lints
All crates of the workspace, the seven library crates and `proto-gen`, SHALL forbid `unsafe`
code and non-ASCII identifiers. They SHALL warn on missing docs, unreachable `pub` items, the
lint group `rust_2018_idioms`, unneeded path qualifiers (`unused_qualifications`), the clippy
groups `pedantic`, `nursery` and `cargo`, and on `unwrap`, `dbg!`, `todo!`, `unimplemented!`,
`unreachable!` and `exit`. The fuzz crate is its own workspace and does not use these lints.

#### Scenario: Unwrap in library code
- **WHEN** library code calls `unwrap` outside a test
- **THEN** clippy warns and CI fails

### Requirement: Allowed lints
The lints that the workspace allows SHALL be listed in the root manifest. `unwrap` SHALL be
allowed in tests. Integration test files and benches MAY allow `clippy::unwrap_used` and
`clippy::disallowed_methods` at their crate root. Each `allow` and `expect` attribute in the
workspace SHALL give a `reason`.

#### Scenario: Unwrap in a test
- **WHEN** a test calls `unwrap`
- **THEN** clippy does not warn

#### Scenario: Attribute without a reason
- **WHEN** an `allow` or `expect` attribute has no `reason`
- **THEN** clippy warns and CI fails

### Requirement: Socket calls go through the wrappers with a time limit
Clippy SHALL reject direct calls to the tokio and standard library TCP connect calls and to the
tokio write, flush and shutdown calls, and SHALL name the wrapper to use instead.

#### Scenario: Direct write
- **WHEN** library code calls `write_all` on a tokio stream
- **THEN** clippy reports it and names `tcp::write_all` as the call to use

### Requirement: Weekly fuzz run
Each Monday at 04:00 UTC, and on demand, the fuzz workflow SHALL run each fuzz target for 60 s
on the nightly toolchain with no stored corpus. All targets SHALL run, also after one fails. The
run SHALL fail when a target fails or when no target is found, and SHALL keep the failing inputs
for 30 days.

#### Scenario: Crash
- **WHEN** a fuzz target crashes on an input
- **THEN** the run runs the other targets, fails, and uploads the input

### Requirement: Fuzz targets for the parsers
The fuzz crate SHALL have the thirteen targets `opack`, `tlv8`, `bplist`, `http`, `companion`,
`mrp`, `dns`, `txt`, `credentials`, `archive`, `datastream`, `challenge` and `hap`. A change to a
parser SHALL come with a fuzz target that calls the changed code. The targets `companion`,
`datastream` and `http` SHALL also feed the input in chunks of changing size and compare the
result with a decode in one piece.

#### Scenario: New parser
- **WHEN** a pull request adds a parser for a new message type
- **THEN** it adds a fuzz target and its entry in the fuzz manifest

### Requirement: Allocation tests on hot paths
The hot paths of `ratv-codec`, `ratv-hap`, `ratv-companion`, `ratv-airplay`, `ratv-mrp`, and the
now playing code and the Companion message dispatch of `ratv`, SHALL have tests that count heap
allocations and fail when a change adds one.

#### Scenario: Extra copy
- **WHEN** a change adds an allocation to the encode of an MRP message into a used buffer
- **THEN** the allocation test fails

### Requirement: Allocation tests check the effect of each call
In every allocation test, each measured call SHALL also check its effect: a value that differs from
the value before the call, or, for a call that must change nothing, that nothing changed. So a
change that skips a code path fails the test.

#### Scenario: Skipped update
- **WHEN** a change makes a measured now playing update return before it stores the new value
- **THEN** the allocation test fails, though the number of allocations went down

#### Scenario: Skipped decode
- **WHEN** a change makes a measured OPACK decode return a value without its entries
- **THEN** the allocation test fails, though the number of allocations went down

### Requirement: Benchmarks of the codecs and ciphers
`ratv-codec`, `ratv-hap`, `ratv-companion` and `ratv-mrp` SHALL have criterion benchmarks for
their hot paths. CI SHALL check that they compile, through clippy with all targets, but SHALL
NOT run them.

#### Scenario: Bench run
- **WHEN** a developer runs `cargo bench -p ratv-codec`
- **THEN** the OPACK, TLV8 and binary plist benchmarks run

### Requirement: One wait limit for tests
A test of `ratv` that waits for something that must come SHALL use `WAIT_LIMIT`, 15 s, unless
it has its own limit, as allowed in "Other limits and waits without a limit are explained". The
`WAIT_LIMIT` of the unit tests and of the fake devices SHALL be equal, and a test SHALL check that.

#### Scenario: Different limits
- **WHEN** a change sets the unit test `WAIT_LIMIT` to 10 s and leaves the fakes at 15 s
- **THEN** the wait limit test fails

### Requirement: Other limits and waits without a limit are explained
In the test code of `ratv`, a `timeout`, `timeout_at` or `wait_within` call with a limit other
than `WAIT_LIMIT` SHALL have a `// Own limit: <reason>` comment. A `timeout_at` call always needs
it. A wait with no limit SHALL have a `// No limit: <reason>` comment. A test SHALL find each such
call without its comment, in the forms that it knows. It reads the code as text, and its first
comment lists the forms that it does not see.

#### Scenario: Bare wait
- **WHEN** a test awaits `rx.recv()` outside a time limit and with no comment
- **THEN** the wait limit test fails and names the file and line

### Requirement: Log test for secrets and personal data
A test SHALL check that the logs of pairing and connections hold no PIN and no credential key in
any common text form, and that personal data shows only with `sensitive-logs`. CI SHALL run it
with and without that feature. The log rules are specified in `logging-and-privacy`.

#### Scenario: PIN logged
- **WHEN** a change logs the PIN as a list of bytes
- **THEN** the log test fails

### Requirement: Fake devices bind to loopback and close cleanly
The fake devices of the tests SHALL listen only on the loopback address. A fake that closes first
SHALL shut down its write side and read until the client closes, at most 1 s, unless the test asks
for a reset on purpose. A fake SHALL fail the test when the client closed without a clean close and
the test did not allow it, or when a client session started and the test did not check the closes or
turn that check off with a reason.

#### Scenario: Unchecked close
- **WHEN** a test starts a client session on a fake device and never checks how the client closed
- **THEN** the fake fails the test when it is dropped

### Requirement: Tests wait for events, not fixed times
Tests SHALL wait for a value or event from the client or the fake device, not for a fixed time,
except a wait that checks that something does not come, or a delay that the test needs on purpose.
A test on an in-memory stream that depends on timers SHALL run with a paused clock.

#### Scenario: Fake log
- **WHEN** a test needs a message that the fake device received
- **THEN** it waits on the log of the fake, which notifies on each write

### Requirement: SonarQube scan scope
The SonarQube scan SHALL run on pushes to `main` and on pull requests from the same repository,
not for Dependabot. It SHALL exclude the generated MRP code (`generated.rs` and `payloads.rs`), the
`.proto` files, test data, the fuzz crate, the tools and build output.

#### Scenario: Pull request from a fork
- **WHEN** a pull request comes from a fork
- **THEN** the SonarQube job is skipped, because the fork gets no secrets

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

#### Scenario: AirPlay flags value
- **WHEN** the `dns` target finds a device with an AirPlay `flags` TXT value
- **THEN** it calls `Device::airplay_password_required`, which parses that value

#### Scenario: Companion rpFl value
- **WHEN** the `dns` target finds a device with a Companion `rpFl` TXT value
- **THEN** it calls `Device::pairing_disabled`, which parses that value

### Requirement: OpenSpec schema validation
CI SHALL validate the workflow schema of the project, `spec-driven-with-adr`, in the OpenSpec job
with the pinned version of the OpenSpec CLI, and SHALL fail when the schema is not valid.

#### Scenario: Schema that is not valid
- **WHEN** a pull request changes `openspec/schemas/spec-driven-with-adr/schema.yaml` so that it is not a valid schema
- **THEN** the OpenSpec job fails

### Requirement: Publish dry run in CI
CI SHALL run `cargo publish --workspace --dry-run --locked` in a job of its own on each pull
request and each push to `main`, without `-D warnings`, and SHALL NOT publish.

#### Scenario: Pull request with a packaging error
- **WHEN** a pull request makes a crate that does not package or does not build from its package
- **THEN** the publish dry run job of CI fails

#### Scenario: Push to main
- **WHEN** a commit is pushed to `main`
- **THEN** the CI run of the push includes the publish dry run job

### Requirement: Fuzz targets build what a short run does not find
The fuzz targets `bplist`, `http` and `credentials` SHALL have a second way to read an input, in
which the target adds the parts of the format that a 60 s run with no stored corpus does not find:
the header, the offset table and the trailer of a binary plist, the lines of an HTTP or RTSP
message, and the hex text of credentials. Each target SHALL also keep the read of an input as it
is.

#### Scenario: Binary plist
- **WHEN** the `bplist` target runs for 60 s with no stored corpus
- **THEN** the run decodes arrays and dictionaries

#### Scenario: HTTP message
- **WHEN** the `http` target runs for 60 s with no stored corpus
- **THEN** the run parses messages with header lines and a body, also a body that comes in a later chunk

#### Scenario: Credentials
- **WHEN** the `credentials` target runs for 60 s with no stored corpus
- **THEN** the run parses credentials and compares them with the bytes of the input

### Requirement: The reach of a new fuzz check is proved
A change that adds a fuzz target, or a check to a fuzz target, SHALL prove that a 60 s run with no
stored corpus reaches the new check. With a temporary panic at the check, the developer makes 5
such runs. Each run SHALL fail with that panic, and at least 4 of the 5 runs SHALL fail in their
first 10 s. The rest of the 60 s is the margin for a slower computer. The panic SHALL NOT be
committed.

#### Scenario: Check that is reached
- **WHEN** a developer puts a panic at a new check of a fuzz target and runs the target 5 times for 60 s, each time with a new, empty folder for the inputs and with no `-seed=` option
- **THEN** each run fails with that panic, and at least 4 of the 5 runs fail in their first 10 s

#### Scenario: One slow run
- **WHEN** 4 of the 5 runs fail with the panic in their first 10 s and one run fails with it after 15 s
- **THEN** the reach of the check is proved

#### Scenario: Check that is not reached in time
- **WHEN** at least one of the 5 runs does not fail with the panic, or 2 or more of them fail with it later than 10 s
- **THEN** the developer changes the target and makes 5 new runs, and removes the panic only when the proof holds

### Requirement: More fuzz targets build what a short run does not find
The fuzz targets `companion`, `archive`, `datastream`, `dns` and `mrp` SHALL have a way to read an
input in which the target adds the parts that a 60 s run with no stored corpus does not find: the
keys of a Companion message, the members of a keyed archive, the plist of a data stream payload,
the records of the known services in an mDNS response, and an app with a player in the MRP state.
Each target SHALL also keep the reads of an input that it had before.

#### Scenario: Companion message
- **WHEN** the `companion` target runs for 60 s with no stored corpus
- **THEN** the run reads the answers with an app and with accounts, the error of a message and the events of the device

#### Scenario: Keyed archive
- **WHEN** the `archive` target runs for 60 s with no stored corpus
- **THEN** the run reads text field data with a document and traits, and reads the Siri setting, and each value is the one that the target put into the archive

#### Scenario: Data stream payload
- **WHEN** the `datastream` target runs for 60 s with no stored corpus
- **THEN** the run returns MRP data from a payload in the known layout and from a payload in another layout

#### Scenario: mDNS response
- **WHEN** the `dns` target runs for 60 s with no stored corpus
- **THEN** the run builds devices with services, addresses and TXT values, and builds follow-up queries

#### Scenario: MRP state
- **WHEN** the `mrp` target runs for 60 s with no stored corpus
- **THEN** the run checks a kept app message and a kept player message that were cut at the size limit, and checks frames while an app is active

### Requirement: Fuzz targets reach the code behind a challenge, a pairing, media archives and the volume
The fuzz targets `challenge`, `hap`, `archive` and `mrp` SHALL have a way to read an input in
which the target adds the parts that a 60 s run with no stored corpus does not find: the scheme
and the parameters of a password challenge, the pairing messages of a device, the members of a
now playing archive and of an info dictionary, and the device info and volume messages of MRP.
Each target SHALL also keep the reads of an input that it had before.

#### Scenario: Password challenge
- **WHEN** the `challenge` target runs for 60 s with no stored corpus
- **THEN** the run reads challenges with a realm and a nonce, and the answer holds the realm and the nonce that the target put in

#### Scenario: Pairing
- **WHEN** the `hap` target runs for 60 s with no stored corpus
- **THEN** the run reads a pair-setup M6 and a pair-verify M2 of a device with a valid signature, and gets the credentials of that device

#### Scenario: Media archives
- **WHEN** the `archive` target runs for 60 s with no stored corpus
- **THEN** the run reads a now playing archive and an info dictionary with a season and an episode, and each value is the one that the target put in

#### Scenario: Volume
- **WHEN** the `mrp` target runs for 60 s with no stored corpus
- **THEN** the run checks the volume state of a device with output devices after volume messages

### Requirement: The mrp fuzz target checks that a repeat is no change
The `mrp` fuzz target SHALL check that the version of the active player stays the same when the
encoded path of the active player is the same before and after a message, and when a message for
the active app is applied a second time.

#### Scenario: Same message again
- **WHEN** the target applies a message for the active app with all fields of the app, also a color with a value that is not a number, and then applies the same message again
- **THEN** the version of the active player is the same after the second message

#### Scenario: Same path
- **WHEN** the encoded path of the active player is the same before and after a frame
- **THEN** the version of the active player is the same

### Requirement: The dns fuzz target checks the AirPlay password flag
The `dns` fuzz target SHALL build a response for one device with an AirPlay `flags` value from a
number of the input, and SHALL check that `Device::airplay_password_required` gives bit `0x80`
of that number.

#### Scenario: Built AirPlay flags value
- **WHEN** the `dns` target builds a response with the AirPlay `flags` value `0x184c4`
- **THEN** it checks that `Device::airplay_password_required` gives true

### Requirement: The dns fuzz target checks the pairing disabled flag
The `dns` fuzz target SHALL build a response for one device with an AirPlay service and a
Companion service, each with or without its value (`acl`, `rpFl`) as the input picks, and SHALL
check that `Device::pairing_disabled` gives the result that these two values stand for.

#### Scenario: Built values of the home setting
- **WHEN** the `dns` target builds a response with AirPlay `acl` `1` and Companion `rpFl` `0x367a6`
- **THEN** it checks that `Device::pairing_disabled` gives true

#### Scenario: Built response with neither value
- **WHEN** the `dns` target builds a response with no `acl` entry and no `rpFl` entry
- **THEN** it checks that `Device::pairing_disabled` gives no value
