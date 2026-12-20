# Design

## Context

Current State Analysis at commit `d6ab4a7`:

- `ratv_mrp::messages::voice_input` (`crates/ratv-mrp/src/messages.rs:459`) builds a new
  `SendVoiceInputMessage` with `packet_descriptions: vec![…]` (`messages.rs:469`).
  `Siri::send_pending` (`crates/ratv/src/mrp.rs:261`) calls it for each packet.
  `siri_pcm_allocations` (`crates/ratv/tests/mrp.rs:715`) expects 1 allocation per push, the
  packet list (`tests/mrp.rs:762`).
- `hkdf_sha512` (`crates/ratv-hap/src/kdf.rs:11`) documents a panic for `N` above 255 * 64
  (`kdf.rs:9`) and has it at run time (`kdf.rs:15`). The `hap-pairing` spec says such a request
  panics.
- The discovery loop allocates `vec![0u8; 9000]` (`crates/ratv/src/discovery.rs:124`). RFC 6762
  limits an mDNS packet, with its IP and UDP headers, to 9000 bytes.
- `fuzz/fuzz_targets/mrp.rs:40` checks a `VolumeState` after each message (UIDs listed once at
  `mrp.rs:48`, the same message again is no change at `mrp.rs:52`), with no second state.
- Allocation tests in 8 files. Measured calls that do not check their effect:
  `crates/ratv-codec/tests/allocations.rs:75` (`opack`: the encode at `:81` and the encoder at
  `:85` clear inside the measure and check nothing; the decodes at `:92` and `:96` drop their
  result), `allocations.rs:101` (`opack_large_table_decode`, decode at `:106`), and
  `crates/ratv-mrp/tests/allocations.rs:317` (the decode baseline of `same_device_info_again`).
  All other measured calls in `crates/*/tests/allocations.rs`, `crates/ratv/tests/mrp.rs:715`,
  `update_allocations` in `crates/ratv/src/now_playing.rs` and `dispatch_allocations` in
  `crates/ratv/src/companion/client.rs` check a value that changes. ADR 0025 says the other
  tests check only the count.
- Current behavior that no spec names:
  - `Txt::parse` uses `String::from_utf8_lossy` for keys and values
    (`crates/ratv-discovery/src/txt.rs:26`, `:27`); no test.
  - `text_input::session` reads `_tiD` (`crates/ratv-companion/src/text_input.rs:39`), fails with
    `InvalidField("_tiD")` (`:44`) and `InvalidField("sessionUUID")` (`:47`), and reads
    `contextBeforeInput` (`:48`), empty when not set (`:50`). Test: `reads_session`.
  - `TouchPhase` (`crates/ratv-companion/src/message.rs:726`): Press 1, Hold 3, Release 4,
    Click 5, sent as `_tPh` (`message.rs:757`). The test checks only Release (`message.rs:1336`).
  - `Protocol` is `#[non_exhaustive]` (`crates/ratv/src/apple_tv.rs:84`); no test.
  - The first data stream number is random (`0x1_0000_0000 | rng::u32()`,
    `crates/ratv/src/airplay.rs:127`);
    `DataStream::new` takes it (`crates/ratv-airplay/src/datastream.rs:62`) and adds 1 per send
    (`datastream.rs:95`). Tests: `reply_echoes_seqno`, `debug_shows_no_buffer_content`
    (`datastream.rs:460`).
  - `SessionCipher::seal_in_place` and `open_in_place` (`crates/ratv-hap/src/cipher.rs:54`, `:64`)
    work in place. Test: `session_cipher` (`crates/ratv-hap/tests/allocations.rs:10`).
  - The OPACK encoder and decoder build a hash table from `SET_FROM` = 32 values
    (`crates/ratv-codec/src/opack.rs:18`, `:522`, `:759`). The spec names it only for the decoder.

## Goals / Non-Goals

**Goals:**
- No allocation per MRP Siri packet, without a change to the public API.
- A compile error for a too long HKDF key.
- Every allocation test checks the effect of each measured call.
- Specs that name the current behavior listed above.

**Non-Goals:**
- A new `ratv_mrp` function that fills a voice message in place: an API addition that only `ratv`
  needs.
- Changes to the behavior of the TXT parser, text input, touch, `Protocol` or the data stream.

## Decisions

- **Reused voice message:** `Siri` keeps one `SendVoiceInputMessage`, made by `voice_input` with an
  empty packet. A private `refill_voice` sets the packet, its size and the start sample in place.
  A message of another shape is replaced by a new one from `voice_input`. After each send,
  `clear_voice` drops the packet, so the shared audio buffer can be reused. A unit test compares the
  reused message with `voice_input` for several packets. Alternative: a public
  `ratv_mrp::messages::refill_voice_input`. Rejected: an API addition for one caller.
- **HKDF check:** `const { assert!(N <= 255 * 64) }` at the start of `hkdf_sha512`. The error shows
  when a call with that `N` is compiled. A `compile_fail` doc test checks it, next to a doc example
  that compiles. The `expect` stays and cannot fail.
- **Fuzz check:** after a device info that applies, a new `VolumeState` gets the same message and
  must give the same UIDs and names in the same order, and the same output device UID. Volumes are
  not compared, because known volumes of devices that stay in the group are kept.
- **Effect asserts:** the codec tests clear the output before the measure and compare after it;
  decodes store their result and compare it with the encoded value. ADR 0037 supersedes ADR 0025.
- **Spec gaps:** the spec deltas hold the text. New behavior text goes into ADDED requirements,
  not into longer ones (project rule).
- **Tests for the spec gaps:** a unit test for TXT bytes that are not UTF-8, a test of all touch
  phase values, checks of the text input errors, a check of the second data stream sequence
  number, and a `compile_fail` doc test for `Protocol`.

Public API: no new items, no signature changes. `hkdf_sha512` with `N` above 255 * 64 does not
compile; it always panicked before it could return.

Bounds: `MAX_PACKET` = 9000 bytes names the existing discovery receive buffer. No new bound.

## Risks / Trade-offs

- [The reused message differs from a new one] → `refill_voice_matches_voice_input` compares them
  for packets of different sizes and starts, and a message of another shape is replaced.
- [The reused message keeps the packet and blocks the reuse of the audio buffer] → `clear_voice`
  runs after each send, also when the send fails; `siri_pcm_allocations` fails if the buffer is
  not reused.
- [Siri audio in logs] → the first packet log uses `VoiceFields`, which drops the audio, and the
  message has no audio after `clear_voice`.
- [A const assert of a generic function shows only for a call that is compiled] → the
  `compile_fail` doc test compiles such a call.

## Migration Plan

Verification: unit test `refill_voice_matches_voice_input` in `crates/ratv/src/mrp.rs`,
`siri_pcm_allocations` (0 allocations per push, feature `opus`), the allocation tests of
`ratv-codec` and `ratv-mrp`, `invalid_utf8_becomes_replacement_char` in
`crates/ratv-discovery/src/txt.rs`, `touch` in `crates/ratv-companion/src/message.rs`,
`reads_session` in `crates/ratv-companion/src/text_input.rs`, `header_layout` in
`crates/ratv-airplay/src/datastream.rs`, the doc
tests in `crates/ratv-hap/src/kdf.rs` and `crates/ratv/src/apple_tv.rs` (features `companion` and
`mrp`), and the MRP fuzz target, built with `cargo check` and clippy on the fuzz crate. All built
with all features and with the feature sets of the project context. No test with a real Apple TV:
the voice packets on the wire are the same.

## Open Questions

None.
