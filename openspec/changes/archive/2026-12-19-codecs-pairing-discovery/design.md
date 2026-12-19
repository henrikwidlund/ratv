# Design

## Context

See proposal.md for why this change exists. It records code that exists; it adds none.

Current State Analysis, measured at commit `eb855fe` on `main`:

**Wire codecs** (`crates/ratv-codec`, no dependencies but `thiserror`):

- TLV8: `write` splits values into 255-byte items (`crates/ratv-codec/src/tlv8.rs:47`);
  `Tlv8::decode` joins an item to a 255-byte item of the same type before it
  (`crates/ratv-codec/src/tlv8.rs:110`, `continues` at line 127). The module docs name the limit:
  a value of a multiple of 255 bytes and a next item of the same type read as one value.
- OPACK: `Encoder::int` picks the width so that the top bit of the last byte
  stays 0 (`crates/ratv-codec/src/opack.rs:313`, two bytes from 0x80 at line 324, `dba24eb`). The
  decoder keeps an object table of all values longer than one byte, with the decoded text of strings
  (`remember` at line 729, `reference` at line 743), so a string reference needs no second UTF-8
  check (`8895b0c`). `MAX_DEPTH` is 32 (line 13). `decode` at line 530, `decode_prefix` at
  line 540. Debug builds count the values of each container (`e055c7e`).
- Binary plist: `decode` at `crates/ratv-codec/src/bplist.rs:397` checks the trailer and the offset
  table and starts a `Budget`: `MAX_VALUES` 100 000 (line 13), string bytes
  `STRING_BYTES_PER_INPUT_BYTE` 16 times the input (line 18) with at least `MIN_STRING_BYTES` 64 KiB
  (line 22), and a limit on reserved container capacity. `MAX_VALUES` and `MAX_DEPTH` exist since
  `42ed0d8`; the string budget came in `8895b0c` and the capacity limit in `e055c7e`. `resolve`
  (line 440) is the one rule for keyed archive UIDs: UID 0 is `$null`, not set.
- Allocations: the crate docs list what the decoders allocate (`crates/ratv-codec/src/lib.rs:7`).
  The OPACK object table keeps `INLINE` 16 entries without allocating
  (`crates/ratv-codec/src/opack.rs:20`, `Table` line 566). The decoder and the `Encoder` both use
  it, so the encoder also allocates past 16 distinct values longer than one byte. The decoder uses
  a hash set from `SET_FROM` 32 entries (`crates/ratv-codec/src/opack.rs:17`).

**HAP pairing** (`crates/ratv-hap`, sans-IO):

- Pair-setup as a chain of state types, so steps cannot run out of order
  (`crates/ratv-hap/src/pair_setup.rs`: `start` line 33, `exchange` line 157, `handle_m6`
  line 220, transient end `into_transient` line 151). Pair-verify in
  `crates/ratv-hap/src/pair_verify.rs` (`start` line 20, contributory check line 60, identifier
  check before the signature line 73). Device error items are read in `expect_state`
  (`crates/ratv-hap/src/lib.rs:43`).
- `SessionCipher` (`crates/ratv-hap/src/cipher.rs:32`) with a key and a counter per direction; the
  open counter moves only after a frame opened (`open_in_place` line 64). Companion uses
  `NonceLayout::CounterFirst`, AirPlay `CounterLast`.
- `Credentials` text form and parse (`crates/ratv-hap/src/credentials.rs:87` and line 125),
  `Debug` with ids only (line 38), constant-time compare of the secret key. Secrets are
  `Zeroizing`; `cc6e22a` made `SharedSecret::derive` return `Zeroizing` and clears the secret
  values of the pairing steps after use. The `accessory` module is behind the `accessory` feature
  (`crates/ratv-hap/src/lib.rs:23`).

**Pairing in `ratv`**:

- `ratv::pair` and `PinPrompt` pick Companion, else AirPlay (`crates/ratv/src/apple_tv.rs:107`
  and line 132).
- Companion: `crates/ratv/src/companion/pairing.rs` (`pair` line 35, `pair_stream` line 48, `finish`
  line 90) and the step runner `pairing_step` in `crates/ratv/src/companion/io.rs:80`, which skips
  other frames, keeps up to `MAX_SKIPPED` 8 of them (line 38) and wraps errors in
  `Error::PairingStep` (`850b9f7`, `74c2ae2`, `dd9a0d4`). The TLV is wrapped in OPACK `_pd` with
  `_pwTy` or `_auTy` (`crates/ratv-companion/src/pairing.rs:38`), and M5 carries `ClientInfo`
  (line 78).
- AirPlay: `crates/ratv/src/mrp.rs:372` (`pair`) and line 412 (`finish`); `POST /pair-pin-start`
  in `crates/ratv-airplay/src/rtsp.rs:111`.
- Input checks: `PairOptions::check` (`crates/ratv/src/options.rs:192`; the zero timeout check
  came in `5fca6a8`, the control character check in `7e25a27`) and `check_pin`
  (`crates/ratv/src/lib.rs:120`, `6be1dfc`).

**Discovery** (`crates/ratv-discovery`, sans-IO, and `crates/ratv/src/discovery.rs`):

- Scan loop in `run` with `RESEND_INTERVAL` 1 s (`crates/ratv/src/discovery.rs:27`) and
  `FOLLOW_UP_GAP` 100 ms (line 31); `ScanOptions` at line 38; `scan` line 86; `bind` line 230;
  `send_addr` line 247; `unicast_answer` line 262. `send_queries` (line 199) sends the follow-up
  queries when records are missing, else the first query. `scan` returns `Collector::devices`
  (line 188), and `scan_until` calls its function with `Collector::complete_devices` (line 160).
- `Collector` in `crates/ratv-discovery/src/collector.rs`: `add` line 330 (TTL 0 skipped at
  line 340), limits `MAX_QUERY_LEN` 1200, `MAX_INSTANCES` 1024, `MAX_HOSTS` 1024,
  `MAX_ADDRESSES` 16 (lines 267 to 278, `e055c7e`, `4c3785f`), `usable` line 250, `address_rank`
  line 257, `follow_up_queries` line 422, `identifiers` line 181, `output_uid` line 195,
  `is_apple_tv` line 215. Names with a dot as one label: `add_question` line 281 (`cc6e22a`).
- DNS parser `crates/ratv-discovery/src/dns.rs` with `MAX_POINTERS` 64 and
  `MAX_NAME_LEN` 255 (lines 6 and 7).
- `Endpoints::from(&Device)` in `crates/ratv/src/apple_tv.rs:72`.

**Tests that cover this change**:

- Unit tests: `crates/ratv-codec/src/{tlv8,opack,bplist}.rs` (10, 31 and 15 tests, among them
  proptest round trips and `decode_never_panics`);
  `crates/ratv-hap/src/{accessory,cipher,credentials,srp,kdf}.rs`;
  `crates/ratv-discovery/src/{collector,dns,txt}.rs`; `crates/ratv/src/discovery.rs` (fake UDP
  responder, follow-up rounds, IPv6 bind).
- Integration tests with fake devices: `crates/ratv/tests/companion.rs`
  (`pairing_creates_credentials`, `pairing_skips_other_frames`, `invalid_pairing_reply_shows_frame`,
  `pairing_close_shows_skipped_frames`, `pairing_timeout_names_step`,
  `pairing_with_too_long_name_fails`, `pairing_with_invalid_pin_fails`,
  `pairing_with_wrong_pin_fails`, `pairing_write_ends_at_the_pairing_timeout`) and
  `crates/ratv/tests/mrp.rs` (`pairing`, `pairing_with_wrong_pin_fails`,
  `pairing_with_invalid_pin_sends_nothing`). Fake device code in `crates/ratv/tests/support/`.
- Allocation tests: `crates/ratv-codec/tests/allocations.rs` (`opack`, `opack_large_table_decode`,
  `tlv8`, `bplist`, `bplist_container_capacity_is_limited`) and
  `crates/ratv-hap/tests/allocations.rs` (`session_cipher`). Benches:
  `crates/ratv-codec/benches/codec.rs`, `crates/ratv-hap/benches/cipher.rs`.
- Fuzz targets: `opack`, `tlv8`, `bplist`, `archive`, `credentials`, `hap`, `companion` (Companion
  pairing replies, `ratv_companion::pairing::decode_reply`), `dns`, `txt`.

## Goals / Non-Goals

**Goals:**

- Record the observable behavior of the three capabilities at `eb855fe` as living specs.
- Record the lasting decisions behind them as ADRs 0002 to 0006.

**Non-Goals:**

- No code, README, CHANGELOG or doc change.
- Connections after pair-verify (`companion-connection`, `mrp-connection`,
  `connection-lifecycle`), the error helpers (`error-model`) and log lines
  (`logging-and-privacy`) are specified by their own capabilities.

## Decisions

The decisions that shape these capabilities are the ADRs this change writes:

- [ADR 0002](../../../../docs/adr/0002-protocol-crates-are-sans-io.md): codecs, HAP and the mDNS
  collector do no I/O; `ratv` runs them with Tokio.
- [ADR 0003](../../../../docs/adr/0003-one-crate-per-protocol-layer.md): one crate per layer, and
  public items such as transient pair-setup stay library API.
- [ADR 0004](../../../../docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md): protocol
  details come from bunatv, then pyatv, and a real device decides (credentials format of pyatv,
  OPACK integer width from a device test).
- [ADR 0005](../../../../docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md): the
  string budget, the OPACK string check, the `Collector` limits, the DNS name limits.
- [ADR 0006](../../../../docs/adr/0006-parsers-are-fuzzed.md): each parser here has a fuzz target,
  with the one gap that ADR 0006 names.
- [ADR 0025](../../../../docs/adr/0025-performance-first-allocations-are-measured.md), written by
  another change: the codec allocation rules are measured by tests.

Public API, unchanged by this change (selection):

```rust
// ratv
pub async fn pair(endpoints: &Endpoints, options: &PairOptions) -> Result<PinPrompt, Error>;
impl PinPrompt { pub async fn finish(self, pin: &str) -> Result<Credentials, Error>; }
pub mod discovery {
    pub async fn scan(options: &ScanOptions) -> Result<Vec<Device>, Error>;
    pub async fn scan_until(options: &ScanOptions, stop: impl FnMut(&Device) -> bool)
        -> Result<Vec<Device>, Error>;
}
// ratv_hap
impl Credentials { pub fn to_secret_string(&self) -> SecretString; } // and FromStr
```

## Risks / Trade-offs

Failure Mode Analysis (wire codecs and parsers, pairing and encryption):

- [A plist references one string or container many times] → values counted per reference,
  string budget, capacity limit; decode fails with a typed error.
- [An OPACK message has many references to one long string] → the text is checked once.
- [Deep nesting in OPACK or plist] → `MAX_DEPTH` 32, `TooDeep`.
- [Very many mDNS answers] → `Collector` limits; records past them are ignored.
- [A DNS name with a pointer loop] → at most 64 pointers and 255 bytes, `InvalidName`.
- [A PIN that is empty or has a character that is not a digit] → refused before M3; nothing is
  sent, so the device does not count a try.
- [A device at the address is not the paired one] → identifier check before the signature,
  `UnknownAccessory`.
- [A changed or replayed frame] → Poly1305 tag check; the counter does not move on failure.
- [Secrets left in memory] → `Zeroizing` types; credentials text as `SecretString`.

Known limits that the code documents and accepts:

- TLV8 has no end mark: a value of a multiple of 255 bytes followed by an item of the same type is
  read as one value. Writers put another type, such as the separator, between them.
- `Device::socket_addr` can give a link-local IPv6 address with scope id 0, which cannot be used
  to connect, when no other address is known.
- `follow_up_queries` can give one query above 1200 bytes when a single question is that long;
  this cannot happen with names from the DNS parser.

## Migration Plan

Nothing to migrate. Verification target: `openspec validate codecs-pairing-discovery --strict`.
The behavior itself is covered by the tests listed under Context, built with all features
(`cargo test --workspace --all-features`) and with the feature loop of `CONTRIBUTING.md`.
