# Design

## Context

Current State Analysis at commit `5c20e94`:

- The feature loop of the lint job (`.github/workflows/ci.yml:57`) has seven sets, without
  `companion,discovery` and `mrp,discovery`. ADR 0030 lists the same seven and names the two
  missing sets as a gap. CONTRIBUTING.md and `openspec/config.yaml` copy the loop.
- The crates `ratv`, `ratv-hap` and `ratv-mrp` set `[package.metadata.docs.rs]` with all
  features and `--cfg docsrs`, and turn on `doc_cfg` with that cfg (`crates/ratv/src/lib.rs:47`).
  CI builds the docs only on stable (`ci.yml:68`). CONTRIBUTING.md:218 says that CI does not run
  the docs.rs build and lists it as a release step.
- `payloads.rs` is written by `proto-gen` and included by `crates/ratv-mrp/src/lib.rs:73`. The
  SonarQube exclusions (`sonar-project.properties:5`) leave out `generated.rs` only. The coverage
  step ignores `generated\.rs` and `tools/` (`ci.yml:232`), but it never counts `payloads.rs`:
  the file holds only `payload!` calls, and llvm-cov maps their lines to the macro. A
  `cargo llvm-cov report` with and without `payloads\.rs` in the ignore regex gives the same
  total, and neither lists the file.
- The `dns` fuzz target calls `name`, `model` and `identifier` of each device
  (`fuzz/fuzz_targets/dns.rs:103`), but not `airplay_features`, `os_version` or `output_uid`
  (`crates/ratv-discovery/src/collector.rs:195-235`). `Device` is `#[non_exhaustive]`, so the
  `txt` target cannot build one.
- `deny.toml` ignores no advisory, warns on multiple versions, allows wildcards and ignores
  private crates for licenses. `release-and-licensing` specifies only the license allow list and
  the sources.
- `.github/workflows/openspec-version.yml:56` runs `--latest` only on the schedule and on a
  manual run. `quality-gates` names the weekly run but not this check.
- `UNPINNED` (`tools/openspec-version.py:32`) matches the package name when no version follows,
  also inside a URL such as `https://www.npmjs.com/package/@fission-ai/openspec`.
- Allocation tests that measure a call without checking its result: `session_cipher` (ratv-hap);
  `frame_roundtrip`, `split_frame_through_receive_buffer` (ratv-companion); `frame_cipher`,
  `data_stream_send`, and the `sync` reply in `data_stream_roundtrip` and `data_stream_split_read`
  (ratv-airplay); `tlv8`, `bplist` (ratv-codec); `encode_into_used_buffer`,
  `frame_split`, `payload_decode` (ratv-mrp).

## Goals / Non-Goals

**Goals:**
- Close the CI and fuzz gaps above, and write the CI rules that exist into the specs.

**Non-Goals:**
- The OPACK allocation tests in `crates/ratv-codec/tests/allocations.rs` (`opack`,
  `opack_large_table_decode`). They also do not check results; they change with the OPACK
  encoder work and are left to it.
- `sensitive-logs` with fewer features in the loop.
- A spec rule that every allocation test checks its effect. The rule in `quality-gates` keeps its
  scope until the OPACK tests follow it.

## Decisions

- **Feature sets:** add `companion,discovery` and `mrp,discovery` to the existing loop.
  Alternative: `cargo hack --feature-powerset`. Rejected: a new tool, and many sets that no host
  uses.
- **docs.rs build:** a separate job with nightly, so it adds no wall time. No `-D warnings`,
  because docs.rs builds with warnings; the stable docs step already fails on warnings.
  `RUSTFLAGS` is cleared, as in the CONTRIBUTING command. Alternative: run it only on the weekly
  schedule. Rejected: a break would show up days later and not on the pull request that caused
  it. The cost: a new nightly can fail a pull request that did not change the docs.
- **Coverage:** no change, see the Context. Alternative: add `payloads\.rs` to the ignore
  regex. Rejected: it changes nothing.
- **dns fuzz target:** call the three methods next to the others. No new target.
- **Version script:** do not count the package name when `/` comes before it. A command starts the
  name after a space or a quote, never after `/`. A URL that names a version after the package
  name still counts as a pin.
- **Allocation tests:** keep the result of the measured call and check it after `measure`, so the
  check itself is not measured. A test that measures many rounds checks the result in each round;
  an assert that passes does not allocate. Where the buffer was cleared in the measured call,
  clear it before `measure`, so the result differs from the value before the call.
- **ADR:** ADR 0030 lists the feature sets, so ADR 0034 supersedes it with the new list. The
  docs.rs job is a decision of its own, ADR 0035.

No public API change.

Bounds: none new. The `docsrs` job has the time limit of 30 minutes, as the build and test jobs.

## Risks / Trade-offs

- [A new nightly breaks `doc_cfg`] → The `docsrs` job fails on all pull requests until a fix
  lands. That is the point of the job: the same build would fail on docs.rs. A release needs a
  passed CI run, so it also blocks releases. For a bug in nightly itself, the job can pin an
  older nightly until it is fixed.
- [The cache key of `Swatinem/rust-cache` holds the `rustc` version, which changes each day on
  nightly] → The `docsrs` job has no cache step, so it does not fill the repository cache with
  entries that are seldom used.
- [The lint job takes longer] → Two more sets with clippy, check, doc tests and docs. The
  measured time is in the pull request.
- [The fuzzer seldom builds a TXT record with `features`] → The method is still called for each
  device found; the weekly 60 s run reaches it when the input has an AirPlay service.

## Migration Plan

Verification: the CI checks of the project context, with the two new feature sets and the
docs.rs build; `cargo +nightly fuzz build dns` and a short run; `python3 tools/openspec-version.py`
with a temporary file that has an npm URL (passes) and one with a command without a version
(fails); the changed allocation tests pass.
