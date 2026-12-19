# Tasks

This change records existing behavior. The groups touch different files and do not depend on
each other, except group 4, which checks all of them.

## 1. Specs

- [x] 1.1 `specs/apple-tv-handle/spec.md`: connect, `from_clients`, `connect_missing`, protocol state, the protocol table, `NotConnected`, argument order, `refresh`, `closed`, `closed_protocol`, `close`, and a Purpose link to `build-features-and-platforms` for the features; checked against `crates/ratv/src/apple_tv.rs` and the tests named in design.md
- [x] 1.2 `specs/error-model/spec.md`: variants, `Argument`, `Protocol` text, `root_cause`, every `is_*` helper, `mrp_device_code`, protocol crate errors; checked against `crates/ratv/src/error.rs` and its unit tests
- [x] 1.3 `specs/siri-voice-input/spec.md`: routing, `SiriDisabled`, `SiriActive`, audio format and limits, Companion events, MRP recording wait, `finish`, release, endpoint rules, PCM, `Siri` traits, tvOS guidance; checked against `crates/ratv/src/siri.rs`, `crates/ratv/src/companion/siri.rs`, `crates/ratv/src/mrp.rs` and the Siri tests

## 2. Design and ADR review

- [x] 2.1 `design.md`: Current State Analysis at `eb855fe` with `file:line` references and the covering tests; notes on the docs and the code listed under Risks / Trade-offs
- [x] 2.2 `adr.md`: in-force ADRs reviewed and ADRs 0014 to 0017 listed

## 3. ADRs

- [x] 3.1 `docs/adr/0014-apple-tv-picks-the-protocol-per-call.md`, dated 2026-12-19; reasons per row cited or marked as reconstructed
- [x] 3.2 `docs/adr/0015-errors-are-typed.md`, dated 2026-12-19; reason cited from `92872ec`
- [x] 3.3 `docs/adr/0016-siri-uses-companion-first.md`, dated 2026-12-19; reason cited from
  `5e1cc2a`, `5a5e6bb` and `22bfecc`; the link between `5e1cc2a` and `5a5e6bb`, Companion first
  after tvOS 27.3 and no MRP try after `SiriDisabled` marked as reconstructed
- [x] 3.4 `docs/adr/0017-readme-for-users-architecture-for-contributors.md`, dated 2026-12-19; reason cited from `0c6c2d1` and `0177582`; the diagram reason marked as reconstructed; the language reason marked as a decision of the maintainer

## 4. Verification

- [x] 4.1 Run `npx -y @fission-ai/openspec@2.4.1 validate apple-tv-handle-and-siri --strict --no-interactive`; it passes
