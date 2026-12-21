# Tasks

The phases touch different files and do not depend on each other.

## 1. Chapter seek while paused

- [ ] 1.1 `chapter` in `crates/ratv/src/apple_tv.rs` calls `self.seek`; rustdoc of `next_chapter`, `chapter` and `skip`
- [ ] 1.2 `paused_chapter_seek_starts_chain` in `crates/ratv/tests/mrp.rs` (fails without 1.1)

## 2. PIN rule

- [ ] 2.1 `is_valid_pin` in `crates/ratv/src/lib.rs` with rustdoc and a doc test; `check_pin` calls it; the rustdoc of the three `PinPrompt::finish` names it
- [ ] 2.2 Unit test `pin_rule` in `crates/ratv/src/lib.rs`

## 3. Apple time

- [ ] 3.1 `crates/ratv-codec/src/time.rs`: `cocoa_time`, `system_time` with rustdoc and a doc test; unit tests `cocoa_epoch`, `system_time_is_the_inverse`, `system_time_out_of_range`
- [ ] 3.2 `ratv-mrp` and `ratv-companion` use `ratv_codec::time`; no `COCOA_EPOCH` outside `ratv-codec`; `ratv_mrp` and `ratv::mrp` re-export both functions; the rustdoc of `NowPlaying::release_date` names `system_time`
- [ ] 3.3 No fuzz target and no allocation test: no parser and no hot path changes

## 4. Docs, release notes and checks

- [ ] 4.1 `CHANGELOG.md` entries; `ratv-codec` content in `crates/ratv/README.md` and `crates/ratv-codec/README.md`
- [ ] 4.2 No test with a real Apple TV: the messages on the wire do not change
- [ ] 4.3 Run the verification lines of the project context
- [ ] 4.4 `npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate pin-check-apple-time-chapter-seek --strict --no-interactive` passes
