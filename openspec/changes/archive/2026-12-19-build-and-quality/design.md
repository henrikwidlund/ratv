# Design

## Context

See proposal.md - Why. This change records existing behavior. It builds nothing.

Current State Analysis, measured at commit `eb855fe`:

**Build, features and platforms**

- Workspace: seven library crates under `crates/` plus `tools/proto-gen` (`Cargo.toml:1-4`).
  Shared version 0.1.0, edition 2024, `rust-version = "1.100"`, license `MIT OR Apache-2.0`
  (`Cargo.toml:6-11`). Path dependencies name version 0.1.0 (`Cargo.toml:14-19`).
- Features of `ratv`: `default = ["companion", "discovery", "mrp"]`, `companion`, `discovery`,
  `mrp`, `opus = ["mrp", "ratv-mrp/opus"]`, `sensitive-logs = []`
  (`crates/ratv/Cargo.toml:13-40`). `ratv-hap`, `thiserror` and `tokio` are not optional
  (`crates/ratv/Cargo.toml:44-51`).
- Module gates: `crates/ratv/src/lib.rs:49-87`. `AppleTv`, `Endpoints`, `Key`, `KeyHold`,
  `PinPrompt`, `Protocol`, `pair` and `Siri` need `companion` and `mrp` (`lib.rs:79-87`);
  `ClientOptions`, `PairOptions` and `MacAddress` need one of them (`lib.rs:82-85`); `Error`,
  `Argument` and the `ratv_hap` re-exports have no gate (`lib.rs:81`, `lib.rs:139`).
  `Error` variants: `Companion` and `PairingStep` need `companion`; `Airplay`, `Mrp`,
  `CommandFailed`, `NotListed` and `mrp_device_code` need `mrp`; `NotConnected` needs both
  (`crates/ratv/src/error.rs:74-169`, `:481`).
  `Endpoints::from(&Device)` needs `discovery` (`crates/ratv/src/apple_tv.rs:71`).
- `opus`: `push_pcm` in `crates/ratv/src/siri.rs:82`, `crates/ratv/src/mrp.rs:147` and
  `crates/ratv/src/companion/siri.rs:157`; `VoiceEncoder` in `crates/ratv-mrp/src/lib.rs:52`;
  `rusty-opus` optional (`crates/ratv-mrp/Cargo.toml:18`, `36-38`).
- `ratv-hap` feature `accessory` (`crates/ratv-hap/Cargo.toml:13-15`): the module `accessory`
  (`src/lib.rs:22`), `srp::SrpServer` (`src/srp.rs:194`) and `SharedSecret::from_bytes`
  (`src/secret.rs:17`). Turned on by the dev-dependencies of `ratv`, `ratv-airplay` and
  `ratv-companion`, and by `fuzz/Cargo.toml`.
- Profiles: `release` with `lto = true`, `codegen-units = 1`; `embedded` inherits `release`
  with `opt-level = "s"`, `strip = true` (`Cargo.toml:61-69`).
- docs.rs: `all-features = true` and `--cfg docsrs` for `ratv`, `ratv-hap` and `ratv-mrp`
  (`crates/ratv/Cargo.toml:114-116`, `crates/ratv-hap/Cargo.toml:41-43`,
  `crates/ratv-mrp/Cargo.toml:29-31`); `feature(doc_cfg)` in their `lib.rs`.
- No C code: `cargo tree -i cc --all-features --target all -e normal,build` finds nothing. `cc`
  is in `Cargo.lock` only through `criterion` (a dev-dependency) and `alloca`.

**Release and licensing**

- `.github/workflows/release.yml`: tag filter (`:5-6`), PR paths (`:7-13`), concurrency
  (`:29-32`), PR dry run (`:35-56`), tag on `main` (`:75-80`), CI passed (`:84-95`), versions
  (`:100-120`), changelog notes (`:124-138`), dry run without token (`:142-143`), skip published
  crates (`:207-225`), trusted publishing in environment `release` (`:163`, `:227-230`),
  `--no-verify` (`:235-242`), file selection by checksum (`:249-288`), attestation (`:290-294`),
  GitHub release and pre-release rule (`:296-315`).
- License files `LICENSE-MIT` and `LICENSE-APACHE` in the root and in each crate; `ratv-mrp`
  also has `LICENSE-MIT-bunatv` and says in `crates/ratv-mrp/README.md` what it covers.
- `deny.toml`: license allow list (`:10-19`), NCSA exception for `libfuzzer-sys` (`:21-24`),
  sources (`:34-38`). `.github/workflows/audit.yml`: triggers (`:2-18`), four checks (`:37-46`).
- `.github/dependabot.yml`: three entries (cargo for the workspace, cargo for `fuzz/`, GitHub
  Actions), daily, 14-day cooldown.
- `scripts/update-locks.sh`: rules in its header comment (`:2-24`), checks (`:27-89`).
- `SECURITY.md`; README "Install" shows the git dependency; CONTRIBUTING "Release" lists the
  steps and the setup for the first release.

**Quality gates**

- `.github/workflows/ci.yml` at `eb855fe`: triggers and `RUSTFLAGS` (`:3-19`); `lint` job with
  format, clippy, generated code and the feature loop (`:22-71`); `test` matrix with Linux and
  Windows on x64 and arm64, macOS rows commented out (`:73-118`); `msrv` (`:120-145`); `embedded`
  (`:147-174`); `fuzz` crate checks (`:176-201`); `coverage` with `--fail-under-lines 90`
  (`:203-232`). Time limits: 30 minutes, 45 for `coverage`.
- `.github/workflows/fuzz.yml`: Monday 04:00 UTC, each target 60 s, 60-minute job.
- Lints: `Cargo.toml:29-59`; `clippy.toml` (`allow-unwrap-in-tests`, `disallowed-methods`).
- Fuzz: `fuzz/Cargo.toml` is its own workspace with 12 `[[bin]]` targets, edition 2024, no
  `[lints]` and no `rust-version`; the targets run on nightly (`fuzz.yml`), CI checks the crate
  on stable (`ci.yml:176-201`);
  `fuzz/fuzz_targets/chunks.rs` is a shared module for chunked input, used by `companion`,
  `datastream` and `http`.
- Allocation tests: `crates/{ratv-codec,ratv-hap,ratv-companion,ratv-airplay,ratv-mrp}/tests/allocations.rs`
  (5, 1, 2, 5 and 6 tests) and unit tests in `crates/ratv/src/now_playing.rs:1724`
  (`update_allocations`) and `crates/ratv/src/companion/client.rs:1958`
  (`dispatch_allocations`). Benches:
  `crates/{ratv-codec,ratv-hap,ratv-companion,ratv-mrp}/benches/`.
- Wait rules: `WAIT_LIMIT` in `crates/ratv/src/lib.rs:95` and
  `crates/ratv/tests/support/watched.rs:14`; checks in `crates/ratv/tests/wait_limit.rs`
  (`waits_use_the_wait_limit` at `:468`, `wait_limits_are_the_same` at `:622`).
- Log test: `crates/ratv/tests/logs.rs` (`assert_no_secrets` at `:38`); CI runs it with all
  features and with the default features (`ci.yml:109-118`).
- Fakes: `crates/ratv/tests/support/{companion_device,mrp_device,close,watched,logs}.rs`; bind
  to `127.0.0.1`; `close_gracefully` with `DRAIN_WAIT` 1 s (`close.rs:7-29`); close checks in
  `ClientCloses` (`close.rs:57-97`).
- `sonar-project.properties` and `.github/workflows/sonarqube.yml`.
- `proto-gen` inherits the workspace lints but declares no `rust-version`
  (`tools/proto-gen/Cargo.toml`); the `msrv` job checks it with the workspace.

**OpenSpec checks (state after the OpenSpec adoption, not at `eb855fe`)**

- The OpenSpec adoption adds the `openspec` job to `.github/workflows/ci.yml` and the workflow
  `.github/workflows/openspec-version.yml`, both with a 10-minute limit. The `openspec` job runs
  `python3 tools/openspec-version.py` and the pinned OpenSpec CLI with `validate --changes --strict`
  and `validate --specs --strict` (ADR 0001). The requirement "OpenSpec validation" and
  the 10-minute limits in `quality-gates` describe this state.

Tests that cover these capabilities: the CI workflows themselves, `wait_limit.rs`, `logs.rs`,
the allocation tests, and the `tcp` and fake device tests.

## Goals / Non-Goals

**Goals:**

- Record the build, release and check rules as they are, so that a change to them is a visible
  spec change.

**Non-Goals:**

- No change to a workflow, manifest, script or doc.
- The log content and the socket wrappers are specified by other capabilities
  (`logging-and-privacy`, `connection-lifecycle`); this change links to them. The sans-IO split of
  the protocol crates is recorded in ADR 0002; `companion-connection`, `mrp-connection` and
  `mrp-now-playing` specify it. How the MRP code is generated is recorded in ADR 0013.

## Decisions

The specs follow the code and the workflows at `eb855fe`, except the OpenSpec checks, which follow
the state after the OpenSpec adoption (see Context). The lasting reasons are in the
ADRs 0026 to 0032 (see adr.md). Requirements name commands and feature names because those are what
a developer observes for build and CI behavior; source code paths and line references stay here.

## Risks / Trade-offs

Differences between docs and code found while writing:

- [README "Supported devices" and CHANGELOG say macOS is supported, but CI tests run only on
  Linux and Windows; the macOS rows were dropped in `723cb4a` because the runners timed out
  waiting for a machine] → The spec states macOS as a supported build platform only; a macOS
  regression is found by hand.
- [Three allowed lints in `Cargo.toml` (`module_name_repetitions`, `missing_errors_doc`,
  `cast_possible_truncation`) have no reason comment] → The spec requires only that the allowed
  lints are listed in the root manifest.
- [Coverage ignores files named `generated.rs` and `tools/`, but `payloads.rs`, also made by
  `proto-gen`, counts] → Recorded as it is.
- [Publish concurrency: GitHub keeps only one waiting run per group, so a third tag pushed while
  one run publishes and one waits cancels the waiting run] → CONTRIBUTING says to push one tag at
  a time and to run a canceled run again.
- [The docs.rs build with `--cfg docsrs` on nightly is not in CI] → It is release step 3 in
  CONTRIBUTING.

## Migration Plan

Nothing to migrate. Verification target: `openspec validate build-and-quality --strict`.
