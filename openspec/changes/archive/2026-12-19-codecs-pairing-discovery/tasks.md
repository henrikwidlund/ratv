# Tasks

## 1. Specs

- [x] 1.1 Write `specs/wire-codecs/spec.md` from `crates/ratv-codec/src/{tlv8,opack,bplist}.rs` at `eb855fe`; verify each limit and error against the code and the unit tests in those files
- [x] 1.2 Write `specs/hap-pairing/spec.md` from `crates/ratv-hap/src/*`, `crates/ratv/src/companion/{pairing,io}.rs`, `crates/ratv-companion/src/pairing.rs`, `pair` and `PinPrompt` in `crates/ratv/src/apple_tv.rs` and `crates/ratv/src/mrp.rs`; verify the error texts against `crates/ratv/tests/companion.rs` and `crates/ratv/tests/mrp.rs`
- [x] 1.3 Write `specs/device-discovery/spec.md` from `crates/ratv-discovery/src/*` and `crates/ratv/src/discovery.rs`; verify the limits and the end rules against the unit tests in those files

## 2. ADRs

- [x] 2.1 Write `docs/adr/0002-protocol-crates-are-sans-io.md`; verify its sources (`docs/ARCHITECTURE.md` "Components", the module docs of the `ratv-*` crates)
- [x] 2.2 Write `docs/adr/0003-one-crate-per-protocol-layer.md`; verify the features against `crates/ratv/Cargo.toml`
- [x] 2.3 Write `docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md`; verify the cited commits `b3537ec` and `cab2307` and the README "Credits"
- [x] 2.4 Write `docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md`; verify each limit it names against the code
- [x] 2.5 Write `docs/adr/0006-parsers-are-fuzzed.md`; verify the targets against `fuzz/Cargo.toml` and the schedule against `.github/workflows/fuzz.yml`

## 3. Design, manifest and validation

- [x] 3.1 Write `design.md` with the Current State Analysis at `eb855fe` and the covering tests, and `adr.md` with the reviewed and created ADRs
- [x] 3.2 Run `openspec validate codecs-pairing-discovery --strict`; it passes
