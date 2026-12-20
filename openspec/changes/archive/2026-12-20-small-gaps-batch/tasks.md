# Tasks

## 1. Code

- [x] 1.1 `Siri` in `crates/ratv/src/mrp.rs` reuses one voice message: `refill_voice` and `clear_voice`
- [x] 1.2 `hkdf_sha512` in `crates/ratv-hap/src/kdf.rs`: compile-time check of `N` and rustdoc
- [x] 1.3 `MAX_PACKET` in `crates/ratv/src/discovery.rs`

## 2. Tests

- [x] 2.1 `refill_voice_matches_voice_input` in `crates/ratv/src/mrp.rs`; `siri_pcm_allocations` expects 0 allocations per push (fails without 1.1)
- [x] 2.2 Doc example and `compile_fail` doc test for `hkdf_sha512` (the second fails without 1.2)
- [x] 2.3 `opack` and `opack_large_table_decode` in `crates/ratv-codec/tests/allocations.rs` and `same_device_info_again` in `crates/ratv-mrp/tests/allocations.rs` check the effect of each measured call
- [x] 2.4 `invalid_utf8_becomes_replacement_char` in `crates/ratv-discovery/src/txt.rs`; all phase values in `touch` in `crates/ratv-companion/src/message.rs`; both error fields in `reads_session` in `crates/ratv-companion/src/text_input.rs`; the second sequence number in `header_layout` in `crates/ratv-airplay/src/datastream.rs`; `compile_fail` doc test for `Protocol` in `crates/ratv/src/apple_tv.rs`
- [x] 2.5 Fuzz: `fuzz/fuzz_targets/mrp.rs` compares the output list of a device info in a new and a used `VolumeState`; no parser change

## 3. Docs, release notes and checks

- [x] 3.1 ADR 0037 supersedes ADR 0025; ADR index updated
- [x] 3.2 `CHANGELOG.md` entry for `hkdf_sha512`
- [x] 3.3 Run the verification lines of the project context
- [x] 3.4 `npx -y @fission-ai/openspec@2.4.1 validate small-gaps-batch --strict --no-interactive` passes
