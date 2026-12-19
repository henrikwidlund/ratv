# build-features-and-platforms Specification

## Purpose

Defines how the ratv crates build: the cargo features of `ratv` and the public API that each one
turns on, the protocol crates and their features, the supported platforms and Rust versions, and
the build profiles.

## Requirements

### Requirement: Default features
The `ratv` crate SHALL turn on the features `companion`, `mrp` and `discovery` by default. The
features `opus` and `sensitive-logs` SHALL be off by default.

#### Scenario: A dependency with no feature list
- **WHEN** a host adds `ratv` as a dependency and names no features
- **THEN** the modules `ratv::companion`, `ratv::mrp` and `ratv::discovery` and the type `AppleTv` are available
- **AND** PCM input for Siri and the full message logs are not built

### Requirement: Each protocol feature adds its module
The feature `companion` SHALL add the module `ratv::companion`, the feature `mrp` SHALL add the
module `ratv::mrp`, and the feature `discovery` SHALL add the module `ratv::discovery`. Each
module SHALL build without the other two features.

#### Scenario: Companion only
- **WHEN** a host builds `ratv` with no default features and only the feature `companion`
- **THEN** `ratv::companion` with its client and `pair` function is available
- **AND** `ratv::mrp` and `ratv::discovery` are not

### Requirement: The combined handle needs both protocols
The crate-root items `ratv::AppleTv`, `ratv::pair`, `ratv::PinPrompt`, `ratv::Endpoints`,
`ratv::Key`, `ratv::KeyHold`, `ratv::Protocol` and `ratv::Siri` SHALL be available only when both
`companion` and `mrp` are on.

#### Scenario: One protocol
- **WHEN** a host builds `ratv` with only the feature `mrp`
- **THEN** `AppleTv` is not available and the host uses `ratv::mrp::Client` and `ratv::mrp::pair`

### Requirement: Endpoints from a scan result need discovery
`Endpoints` SHALL convert from a discovered `Device` only when the feature `discovery` is on in
addition to `companion` and `mrp`.

#### Scenario: Scan and connect
- **WHEN** a host builds with the default features and scans for devices
- **THEN** it can make `Endpoints` from a found `Device` with `Endpoints::from`

### Requirement: Items that need no protocol feature
`Error`, `Argument`, `Credentials`, `ExposeSecret` and `SecretString` SHALL be available in every
feature set, also with no features. `ClientOptions`, `PairOptions` and `MacAddress` SHALL be
available when `companion` or `mrp` is on.

#### Scenario: No features
- **WHEN** a host builds `ratv` with no features
- **THEN** the build succeeds and `ratv::Error` and `ratv::Credentials` are available

### Requirement: Error variants follow the features
The variants `Companion` and `PairingStep` of `Error` SHALL exist only with `companion`. The
variants `Airplay`, `Mrp`, `CommandFailed` and `NotListed` and the method `mrp_device_code`
SHALL exist only with `mrp`. The variant `NotConnected` SHALL exist only with both `companion`
and `mrp`. The other variants SHALL exist in every feature set.

#### Scenario: Match on a Companion error
- **WHEN** a host builds with only the feature `mrp`
- **THEN** `Error::Companion` and `Error::PairingStep` do not exist and `Error::mrp_device_code` does

### Requirement: Optional dependencies follow the features
A protocol crate SHALL be built only when a feature that needs it is on: `companion` builds
`ratv-companion`, `mrp` builds `ratv-airplay` and `ratv-mrp`, `discovery` builds
`ratv-discovery`. `tracing` SHALL be built only when one of these three features is on.
`ratv-hap` and `tokio` SHALL be dependencies in every feature set.

#### Scenario: Small build
- **WHEN** `ratv` is built with only the feature `companion`
- **THEN** `ratv-airplay`, `ratv-mrp` and `ratv-discovery` are not built

#### Scenario: No features
- **WHEN** `ratv` is built with no features
- **THEN** neither `tracing` nor any protocol crate other than `ratv-hap` and `ratv-codec` is built

### Requirement: The opus feature adds PCM input for Siri
The feature `opus` SHALL turn on `mrp` and the Opus encoder of `ratv-mrp`, and SHALL add
`push_pcm` to the Siri sessions of `AppleTv`, `ratv::companion` and `ratv::mrp`. Without `opus`,
a Siri session SHALL take only Opus packets. Siri behavior is specified in `siri-voice-input`.

#### Scenario: PCM input
- **WHEN** a host builds with the features `companion`, `mrp` and `opus`
- **THEN** it can send PCM to a Siri session with `push_pcm`

#### Scenario: Opus feature alone
- **WHEN** a host builds with no default features and only `opus`
- **THEN** `ratv::mrp` is available, because `opus` turns on `mrp`

### Requirement: The sensitive-logs feature adds no API
The feature `sensitive-logs` SHALL add no public items and SHALL turn on no other feature. What it
changes in the logs is specified in `logging-and-privacy`.

#### Scenario: Same API
- **WHEN** a host turns on `sensitive-logs`
- **THEN** the public API of `ratv` is the same as without it

### Requirement: Protocol crates and their features
The workspace SHALL hold seven library crates: `ratv`, `ratv-codec`, `ratv-hap`,
`ratv-companion`, `ratv-airplay`, `ratv-mrp` and `ratv-discovery`. The feature `opus` of
`ratv-mrp`, off by default, SHALL add `VoiceEncoder`, which encodes PCM as Opus packets. The
input format is specified in `siri-voice-input`.

#### Scenario: Encoder without the feature
- **WHEN** a host builds `ratv-mrp` with its default features
- **THEN** `ratv_mrp::VoiceEncoder` does not exist and no Opus encoder is built

### Requirement: The accessory feature of ratv-hap
The feature `accessory` of `ratv-hap`, off by default, SHALL add the Apple TV side of pairing,
for fake devices in tests: the module `ratv_hap::accessory`, the type `ratv_hap::srp::SrpServer`
and the function `SharedSecret::from_bytes`. Only the dev-dependencies of `ratv`, `ratv-airplay`
and `ratv-companion` and the fuzz crate turn it on. The pairing protocol is specified in
`hap-pairing`.

#### Scenario: Fake device in tests
- **WHEN** a test crate turns on `ratv-hap/accessory`
- **THEN** it can answer pair-setup and pair-verify as an Apple TV does

#### Scenario: Normal build
- **WHEN** a host builds `ratv` with any feature set
- **THEN** `ratv_hap::accessory` is not built

### Requirement: Supported platforms with no C code
The crates SHALL build for Linux, macOS and Windows on x64 and arm64, including
`aarch64-unknown-linux-gnu`. A build of the library crates with all features SHALL compile no C
code and need no C compiler. Only test and bench dependencies and the fuzz crate may build C code.

#### Scenario: ARM Linux board
- **WHEN** `ratv` is built with all features for `aarch64-unknown-linux-gnu`
- **THEN** the build needs only the Rust toolchain and its target

### Requirement: Rust edition and minimum Rust version
All crates of the workspace, the seven library crates and `proto-gen`, SHALL use Rust
edition 2024 and SHALL build with Rust 1.100, the `rust-version` of the workspace. The seven library
crates SHALL declare that `rust-version`. The fuzz crate is its own workspace: it uses
edition 2024, declares no `rust-version`, and its targets run on the nightly toolchain.

#### Scenario: Oldest supported toolchain
- **WHEN** the workspace is checked with Rust 1.100, all features and all targets
- **THEN** the check passes

### Requirement: Release and embedded build profiles
The `release` profile SHALL use link-time optimization with one codegen unit. The `embedded`
profile SHALL inherit `release`, optimize for size (`opt-level = "s"`) and strip symbols. The
profiles apply only to builds in this workspace; a host sets its own profile.

#### Scenario: Size build
- **WHEN** a developer in the ratv workspace runs `cargo build -p ratv --profile embedded`
- **THEN** the library is built with opt-level "s"; a binary linked with this profile also gets LTO and no symbols

### Requirement: Docs show the feature of each item
The crates `ratv`, `ratv-hap` and `ratv-mrp` SHALL build their docs on docs.rs with all features
and the `docsrs` cfg, so that each feature-gated item shows the feature it needs.

#### Scenario: docs.rs page
- **WHEN** a user opens the docs.rs page of `AppleTv`
- **THEN** the page shows that it needs the features `companion` and `mrp`
