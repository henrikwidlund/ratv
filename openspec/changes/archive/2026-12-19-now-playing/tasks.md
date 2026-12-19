# Tasks

The behavior exists at `eb855fe`. These tasks record it.

## 1. Specs

- [x] 1.1 Write `specs/mrp-now-playing/spec.md` from `crates/ratv-mrp/src/player.rs` and the state part of `crates/ratv/src/mrp.rs`; each requirement is covered by the unit tests in `player.rs` or the fake device tests in `crates/ratv/tests/mrp.rs`
- [x] 1.2 Write `specs/companion-now-playing/spec.md` from `crates/ratv-companion/src/now_playing.rs` and the now playing part of `crates/ratv/src/companion/client.rs`; covered by the unit tests in `now_playing.rs` and `crates/ratv/tests/companion.rs`
- [x] 1.3 Write `specs/merged-now-playing/spec.md` from `crates/ratv/src/now_playing.rs` and the getters in `crates/ratv/src/apple_tv.rs`; covered by the unit tests in `now_playing.rs` and `crates/ratv/tests/{both,companion}.rs`
- [x] 1.4 Write `specs/artwork/spec.md` from `crates/ratv-mrp/src/artwork.rs`, `artwork` in `crates/ratv/src/mrp.rs` and `crates/ratv/src/apple_tv.rs`, and `artwork_url_sized` in `player.rs`; covered by the unit tests in `artwork.rs` and `player.rs` and the `session` test in `crates/ratv/tests/mrp.rs`

## 2. ADRs

- [x] 2.1 Write `docs/adr/0022-now-playing-is-mrp-with-companion-merged.md`, reason from PR #7 and the README
- [x] 2.2 Write `docs/adr/0023-tvos-quirks-are-handled-only-with-device-evidence.md`, examples with commit hashes
- [x] 2.3 Write `docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md`, reason from `fdf9c69` and `0df8f2f`
- [x] 2.4 Write `docs/adr/0025-performance-first-allocations-are-measured.md`, reconstructed reason marked as such

## 3. Validation

- [x] 3.1 Run `openspec validate now-playing --strict`; it passes
