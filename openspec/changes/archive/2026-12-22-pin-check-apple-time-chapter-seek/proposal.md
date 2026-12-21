# Proposal

## Why

Three gaps make hosts of the library keep their own copy of a rule, or give a wrong position:

- While the item is paused, `next_chapter` or `previous_chapter` in an app without the chapter
  command seeks, but a `skip` right after it does not build on the chapter start. The device
  reports a seek up to about 1 s later, so the skip starts from the old position and lands outside
  the new chapter. `seek` followed by `skip` does not have this problem.
- The PIN rule (not empty, only the digits 0 to 9) is private. `PinPrompt::finish` uses up the
  prompt on a bad PIN, so a host must check the input of the user first, with its own copy of the
  rule.
- The library converts a `SystemTime` to MRP time (`cocoa_time`) but not back. A host that shows an
  MRP time, for example a release date, keeps its own copy of the 2001-01-01 epoch. Inside the
  workspace the epoch constant exists in two crates, `ratv-mrp` and `ratv-companion`.

## What Changes

- A chapter call that seeks acts as `seek`: while paused, a skip right after it builds on the
  chapter start. A chapter call that sends the chapter command still ends the chain of skips.
- New `ratv::is_valid_pin(pin: &str) -> bool`, the rule that `PinPrompt::finish` checks.
- New module `ratv_codec::time` with `cocoa_time` (moved from `ratv-mrp`) and the new
  `system_time(cocoa: f64) -> Option<SystemTime>`. `ratv_mrp` and `ratv::mrp` give both under the
  same names. The epoch constant exists only in `ratv-codec`; `ratv-companion` uses `cocoa_time`.

Not a breaking change: `ratv_mrp::cocoa_time` and `ratv::mrp::cocoa_time` keep their paths and
their behavior.

Protocol messages: MRP `SendCommandMessage` with `SeekToPlaybackPosition`, with the same fields as
today. A chapter seek sends the same message as before. A skip right after it sends a seek as
before, to the chapter start plus the seconds. Checked against the fake MRP device. No test with a
real Apple TV: the messages do not change, and the chain of seeks while paused was tested with the
Apple TV app on tvOS 27.2.1 for the `skip-while-paused-seeks` change (ADR 0038). The other two
parts send nothing.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `playback-control`: a chapter call that seeks while paused starts the chain of skips, and does
  not end it.
- `hap-pairing`: the PIN rule can be checked before `finish`.
- `wire-codecs`: conversion between a `SystemTime` and Apple time.

## Impact

- Code: `crates/ratv/src/apple_tv.rs` (`chapter`), `crates/ratv/src/lib.rs` (`is_valid_pin`),
  `crates/ratv-codec/src/time.rs` (new), `crates/ratv-codec/src/lib.rs`,
  `crates/ratv-mrp/src/player.rs`, `crates/ratv-mrp/src/lib.rs`,
  `crates/ratv-companion/src/now_playing.rs`, `crates/ratv/src/mrp.rs`.
- Tests: `paused_chapter_seek_starts_chain` in `crates/ratv/tests/mrp.rs`, unit tests in
  `crates/ratv-codec/src/time.rs`, a unit test and a doc test for `is_valid_pin` in
  `crates/ratv/src/lib.rs`, a doc test for `system_time`.
- Docs: `CHANGELOG.md`, `crates/ratv/README.md` and `crates/ratv-codec/README.md` (content of
  `ratv-codec`), rustdoc of the three `PinPrompt::finish` (`crates/ratv/src/apple_tv.rs`,
  `crates/ratv/src/companion/pairing.rs`, `crates/ratv/src/mrp.rs`) and of
  `NowPlaying::release_date` (`crates/ratv-mrp/src/player.rs`).
