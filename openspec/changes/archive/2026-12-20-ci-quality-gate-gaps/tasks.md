# Tasks

## 1. CI and tools

- [x] 1.1 `ci.yml` feature loop: add `companion,discovery` and `mrp,discovery`
- [x] 1.2 `ci.yml`: new job `docsrs` (nightly, all features, `--cfg docsrs`, no `-D warnings`, 30 minutes)
- [x] 1.3 `sonar-project.properties`: leave out `payloads.rs`
- [x] 1.4 `tools/openspec-version.py`: the package name after `/` is not a command

## 2. Fuzz and tests

- [x] 2.1 `fuzz/fuzz_targets/dns.rs`: call `output_uid`, `os_version` and `airplay_features`
- [x] 2.2 Allocation tests check the result of each measured call: `session_cipher` (ratv-hap), `frame_roundtrip` and `split_frame_through_receive_buffer` (ratv-companion), `frame_cipher`, `data_stream_send`, `data_stream_roundtrip` and `data_stream_split_read` (ratv-airplay), `tlv8` and `bplist` (ratv-codec), `encode_into_used_buffer`, `frame_split` and `payload_decode` (ratv-mrp)

## 3. Docs and checks

- [x] 3.1 `CONTRIBUTING.md`, `docs/workflow.md`, `openspec/config.yaml`: the new feature sets and the docs.rs command
- [x] 3.2 ADR 0034 supersedes ADR 0030; ADR 0035 for the docs.rs job; `docs/adr/README.md` index
- [x] 3.3 Run the verification lines of the project context, the docs.rs build, `cargo +nightly fuzz build dns` and a short `dns` run; `tools/openspec-version.py` with a temporary npm URL (passes) and a command without a version (fails); note the lint job time before and after in the pull request
- [x] 3.4 `npx -y @fission-ai/openspec@2.4.1 validate ci-quality-gate-gaps --strict --no-interactive` passes
