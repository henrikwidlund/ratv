# Proposal

## Why

Some checks miss code, and some rules that CI enforces are in no spec:

- The CI feature loop does not build `companion,discovery` or `mrp,discovery`. A host that scans
  and uses one protocol builds one of these sets. Each set turns on its own mix of optional
  dependencies, so a missing feature or dead code in one of them is not found.
- docs.rs builds the docs with nightly and `--cfg docsrs`. CI never does, so a nightly change
  that breaks `doc_cfg` is found only after a release.
- The SonarQube scan counts `payloads.rs`, which `proto-gen` writes, like `generated.rs`. (The
  coverage limit does not count it; see the design.)
- The `dns` fuzz target does not call `Device::airplay_features`, `os_version` or `output_uid`,
  so the parser of the AirPlay `features` value is not fuzzed (the gap that ADR 0006 names).
- The rules in `deny.toml` for advisories, duplicate versions and wildcards are in no spec.
- The weekly check of the OpenSpec version workflow for a newer OpenSpec release is in no spec.
- `tools/openspec-version.py` reports a URL that names the package, such as its npm page, as a
  command without a version.
- Several allocation tests measure a call but do not check that it did its work. A change that
  skips the work makes fewer allocations and still passes.

## What Changes

- CI feature loop: add `companion,discovery` and `mrp,discovery`.
- New CI job `docsrs`: the workspace docs with nightly, all features and `--cfg docsrs`.
- SonarQube leaves out `payloads.rs`.
- The `dns` fuzz target calls the three `Device` methods.
- `tools/openspec-version.py` does not count the package name after `/` (a URL path).
- The allocation tests of `ratv-hap`, `ratv-companion`, `ratv-airplay`, `ratv-mrp` and the TLV8
  and binary plist tests of `ratv-codec` check the result of each measured call.
- Specs for the `deny.toml` rules and the weekly OpenSpec release check.

Not a breaking change. No change to the library code. Users notice nothing, so no `CHANGELOG.md`
entry.

Protocol messages: none. No test with a real Apple TV: nothing on the wire changes.

No new dependencies. The `docsrs` job installs the nightly toolchain.

## Capabilities

### New Capabilities

### Modified Capabilities

- `quality-gates`: two more feature sets, the docs.rs job, SonarQube without `payloads.rs`, the
  `dns` fuzz target calls each TXT method, the weekly OpenSpec release check.
- `release-and-licensing`: the advisory, duplicate and wildcard rules of `cargo deny`.

## Impact

- CI: `.github/workflows/ci.yml`, `sonar-project.properties`.
- Tools: `tools/openspec-version.py`.
- Fuzz: `fuzz/fuzz_targets/dns.rs`.
- Tests: `crates/ratv-hap/tests/allocations.rs`, `crates/ratv-companion/tests/allocations.rs`,
  `crates/ratv-airplay/tests/allocations.rs`, `crates/ratv-codec/tests/allocations.rs`,
  `crates/ratv-mrp/tests/allocations.rs`.
- Docs: `CONTRIBUTING.md`, `docs/workflow.md`, `openspec/config.yaml`, new ADR 0034 that
  supersedes ADR 0030, new ADR 0035 for the docs.rs job, `docs/adr/README.md`.
- CI time: the lint job runs four more commands for each of the two new feature sets. The
  `docsrs` job runs in parallel and adds no wall time.
