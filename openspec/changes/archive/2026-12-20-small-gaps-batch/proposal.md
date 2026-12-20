# Proposal

## Why

Some small gaps make the library slower, harder to check or harder to read:

- Each MRP Siri voice packet allocates a new packet list, about 50 times a second while the user
  speaks. The other parts of the packet path allocate nothing.
- `ratv_hap::kdf::hkdf_sha512` with a key length above 255 * 64 bytes compiles and then always
  panics. The error can be found when the code is built.
- Some allocation tests check only the number of allocations. A change that skips the work of a
  call then passes with fewer allocations.
- The fuzz target for MRP does not check that the output list of a device info is the same for a
  new volume state and a state that has seen other messages.
- The discovery loop uses the receive buffer size 9000 with no name or reason.
- Some behavior of the current code is not in the specs: TXT bytes that are not UTF-8, how the
  focused text field is read, the wire values of touch phases, `Protocol` being
  `#[non_exhaustive]`, the first data stream sequence number, the session cipher that does not
  allocate, and the hash lookup of the OPACK encoder.

## What Changes

- The MRP Siri stream reuses one voice message for all packets, so a packet allocates nothing.
  `ratv_mrp::messages::voice_input` does not change.
- `hkdf_sha512` with `N` above 255 * 64 does not compile.
- Every allocation test checks the effect of each measured call. New ADR 0037 supersedes ADR
  0025, which asked this only of the now playing tests.
- The MRP fuzz target compares the output list of a device info in a new and in a used
  `VolumeState`.
- The discovery receive buffer size is a named constant.
- New requirements write down the current behavior listed above.

Not a breaking change for released code: there is no release yet. Code that calls `hkdf_sha512`
with `N` above 255 * 64 always panicked; it now fails to build.

Protocol messages: MRP `SendVoiceInputMessage` keeps the same fields and values. No test with a
real Apple TV is needed: the encoded bytes of each voice packet are the same, and a unit test
compares the reused message with a new one for each packet.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `quality-gates`: every allocation test checks the effect of each measured call.
- `wire-codecs`: the OPACK encoder looks up written values by hash from 32 values; the decoder
  requirement names ADR 0037.
- `hap-pairing`: a too long HKDF key does not compile; the session cipher does not allocate.
- `device-discovery`: TXT bytes that are not UTF-8 are replaced with U+FFFD.
- `device-services`: how the focused text field is read from `_tiD`.
- `keys-and-touch`: the wire values of touch phases.
- `apple-tv-handle`: `Protocol` is `#[non_exhaustive]`.
- `mrp-connection`: the first data stream sequence number.

## Impact

- Code: `crates/ratv/src/mrp.rs` (`Siri`), `crates/ratv-hap/src/kdf.rs`,
  `crates/ratv/src/discovery.rs`, `fuzz/fuzz_targets/mrp.rs`.
- Tests: `crates/ratv/tests/mrp.rs` (`siri_pcm_allocations`), a unit test in
  `crates/ratv/src/mrp.rs`, `crates/ratv-codec/tests/allocations.rs`,
  `crates/ratv-mrp/tests/allocations.rs`, unit tests in `crates/ratv-discovery/src/txt.rs`,
  `crates/ratv-companion/src/message.rs`, `crates/ratv-companion/src/text_input.rs` and
  `crates/ratv-airplay/src/datastream.rs`, doc tests in `crates/ratv-hap/src/kdf.rs` and
  `crates/ratv/src/apple_tv.rs`.
- Docs: `docs/adr/0037-…` and the ADR index, `CHANGELOG.md`.
