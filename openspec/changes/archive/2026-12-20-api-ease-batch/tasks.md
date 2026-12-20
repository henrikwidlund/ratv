# Tasks

## 1. Code

- [x] 1.1 `ratv::Siri::send` takes `&[u8]` in `crates/ratv/src/siri.rs`; update `crates/ratv/examples/remote.rs` and the README Siri examples
- [x] 1.2 Empty `ScanOptions::services` returns at once in `crates/ratv/src/discovery.rs`, with rustdoc
- [x] 1.3 `MediaControlFlags` constants of type `Self`, `contains(Self)` and `BitOr` in `crates/ratv-companion/src/message.rs`
- [x] 1.4 `position_at` on `NowPlaying` in `crates/ratv-mrp/src/player.rs` and `crates/ratv-companion/src/now_playing.rs`, with rustdoc; `crates/ratv/examples/remote.rs` and `crates/ratv/examples/mrp.rs` use it

## 2. Tests

- [x] 2.1 `apple_tv_siri_send_allocations` in `crates/ratv/tests/companion.rs` (0 allocations) and `crates/ratv/tests/mrp.rs` (2 allocations), each send checks its effect
- [x] 2.2 `no_services_returns_at_once` in `crates/ratv/src/discovery.rs` (fails without 1.2)
- [x] 2.3 All flag values and `|` in `events` in `crates/ratv-companion/src/message.rs`
- [x] 2.4 `position_at` in `crates/ratv-mrp/src/player.rs`, and with 0 allocations in `crates/ratv-mrp/tests/allocations.rs`; `position_at` checks in `full_then_partial` in `crates/ratv-companion/src/now_playing.rs`
- [x] 2.5 Fuzz: no parser change, no fuzz target change

## 3. Docs, release notes and checks

- [x] 3.1 `CHANGELOG.md` entries, **BREAKING** for 1.1 and 1.3
- [x] 3.2 Run the verification lines of the project context
- [x] 3.3 `npx -y @fission-ai/openspec@2.4.1 validate api-ease-batch --strict --no-interactive` passes
