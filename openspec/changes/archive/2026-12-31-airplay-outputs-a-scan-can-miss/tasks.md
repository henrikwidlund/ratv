# Tasks

## 1. Output UID

- [x] 1.1 In `crates/ratv-discovery/src/collector.rs`, `Device::output_uid` gives `pi` when there is no `psi`; update its docs
- [x] 1.2 Unit test `output_uid_is_psi_or_pi` (fails without 1.1). The fuzz target `dns` calls `output_uid`

## 2. Service query (no shared code with phase 1)

- [x] 2.1 In `crates/ratv/src/discovery.rs`, a round of the 1 s interval sends the first query and then the queries for the missing records; an early round sends only the queries for the missing records
- [x] 2.2 Unit tests `service_query_repeats_while_records_are_missing` and `an_empty_answer_brings_no_early_service_query` (both fail without 2.1)

## 3. Records

- [x] 3.1 `CHANGELOG.md` entries under "Discovery and pairing"
- [x] 3.2 `npx -y @fission-ai/openspec@2.4.1 validate --changes --strict --no-interactive` passes
- [x] 3.3 Scan of a real network with an Apple TV and AirPlay speakers; the pull request names the models and the tvOS version (run on 2026-12-31: an Apple TV 4K (AppleTV18,1) with tvOS 27.3.1 and a Denon AVC-A10H, which has `pi` and no `psi`, were found with an output UID in three scans)
