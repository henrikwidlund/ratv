# Tasks

## 1. The getter

- [x] 1.1 `Device::pairing_disabled` in `crates/ratv-discovery/src/collector.rs`: the AirPlay `acl` value when it is `0` or `1`, else bit `0x04` of Companion `rpFl`; the rustdoc states the rule and the measured delays
- [x] 1.2 Unit test `pairing_disabled_from_acl_and_rpfl`: `acl` `0` with bit `0x04` set gives false; it fails with the rule of commit `d7d96fd`
- [x] 1.3 `fuzz/fuzz_targets/dns.rs`: the check `access` expects the AirPlay value when it is known, else the Companion value; the target builds

## 2. Probe, docs and checks

- [x] 2.1 `crates/ratv/examples/txt_change_probe.rs` and its `[[example]]` entry in `crates/ratv/Cargo.toml`
- [x] 2.2 Test with a real Apple TV, approved by the maintainer: one run of `txt_change_probe` with 4 changes (AppleTV18,1, tvOS 27.3.1); the results are in `design.md`
- [x] 2.3 `crates/ratv/README.md` (tested devices): the measured delays
- [x] 2.4 `CHANGELOG.md`: the entry of `Device::pairing_disabled` states the rule
- [x] 2.5 Run the verification lines of the project context
- [x] 2.6 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate pairing-disabled-acl-first --strict --no-interactive` passes

## Workflow follow-up

- Archive the change in its own commit right after the work commit.
- Tell the Apple TV driver session the commit and the changed result.
