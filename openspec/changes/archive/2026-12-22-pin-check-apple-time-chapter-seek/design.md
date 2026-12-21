# Design

## Context

Current State Analysis at commit `40e8c47`:

- `AppleTv::chapter` (`crates/ratv/src/apple_tv.rs:1548`) ends the chain of seeks while paused and
  then sends the jump. For `ChapterJump::Seek(s)` it calls `mrp::Client::seek`
  (`apple_tv.rs:1563`). `AppleTv::seek` (`apple_tv.rs:1202`) stores its target first
  (`PausedSkips::seek`, `crates/ratv/src/paused_skips.rs:86`), so that a skip right after it builds
  on the target. The chapter seek stores nothing, so the next skip starts from the reported
  position, which the device updates up to about 1 s later.
- `check_pin` (`crates/ratv/src/lib.rs:122`) is private. Its 2 callers are the two `finish_inner`
  functions (`crates/ratv/src/companion/pairing.rs:96`, `crates/ratv/src/mrp.rs:494`), after the
  prompt was taken by value.
- `COCOA_EPOCH` exists 2 times: `crates/ratv-mrp/src/player.rs:19` and
  `crates/ratv-companion/src/now_playing.rs:16`. `cocoa_time` (`player.rs:116`) is public in
  `ratv-mrp` and `ratv::mrp`. `ratv-companion` has the same match in
  `NowPlaying::position_at` (`now_playing.rs:225`). No crate converts MRP time to a `SystemTime`.
  `ratv-mrp` and `ratv-companion` do not depend on each other; both depend on `ratv-codec`.

## Goals / Non-Goals

**Goals:**
- A skip right after a chapter seek while paused builds on the chapter start.
- One public PIN rule, used by `finish`.
- One epoch constant in the workspace, and a public conversion in both directions.

**Non-Goals:**
- A change to when a chapter call seeks or sends the command.
- A PIN length rule: the device decides the length.
- A typed MRP time: `cocoa_time` and the `now` arguments stay `f64`.

## Decisions

- **Chapter seek:** `chapter` calls `self.seek(s)` for `ChapterJump::Seek(s)`. `seek` stores the
  target when the rule for skips while paused applies and ends the chain otherwise, and a failed
  or canceled seek ends the chain. The finite check of `seek` cannot fail: chapter starts that are
  not finite are dropped when the item is read. The `ChapterJump::Command` branch ends the chain before
  it sends the command. The chain is not ended at the start of `chapter`: a chapter seek after
  skips keeps the range of the chain, as `seek` does, and a call that fails with `NoChapter` or
  `Closed` sends nothing. Alternative: store the target inside `chapter`.
  Rejected: a second copy of what `seek` does.
- **PIN rule:** `ratv::is_valid_pin` at the crate root, behind `companion` or `mrp` like the
  `PinPrompt` types of the two protocols. `check_pin` calls it, so there is one rule.
  Alternative: a method on each `PinPrompt`. Rejected: the rule needs no prompt, and there are
  three prompt types.
- **Apple time:** new module `ratv_codec::time` with `cocoa_time` and `system_time`. `ratv-codec`
  is the only crate that both `ratv-mrp` and `ratv-companion` use, and its formats already hold
  dates as seconds since 2001-01-01. `ratv_mrp` re-exports both, so `ratv_mrp::cocoa_time` keeps
  its path. Alternatives: a public function only in `ratv-mrp`, with `ratv-companion` keeping its
  constant (rejected: two copies of the epoch); `ratv-companion` depends on `ratv-mrp` (rejected:
  ADR 0003, a Companion-only build must not compile MRP).
- **`system_time` result:** `Option<SystemTime>`. `None` for NaN, infinite values and times that
  `SystemTime` cannot hold, so the function cannot panic on a value from the device.

Public API, not a breaking change:

```rust
// ratv (features `companion` or `mrp`)
#[must_use]
pub fn is_valid_pin(pin: &str) -> bool;

// ratv_codec::time, also `ratv_mrp::{cocoa_time, system_time}` and `ratv::mrp::{…}`
#[must_use]
pub fn cocoa_time(t: SystemTime) -> f64;
#[must_use]
pub fn system_time(cocoa: f64) -> Option<SystemTime>;
```

```rust
if !ratv::is_valid_pin(input) {
    // Ask again. The prompt is still usable.
}
let released = np.release_date.and_then(ratv::mrp::system_time);
```

Bounds: none added. The chain of seeks keeps its 3 s limit.

## Risks / Trade-offs

Failure Mode Analysis (public API, pairing input):

- [`is_valid_pin` and `finish` drift apart] → `check_pin` calls `is_valid_pin`; there is no second
  rule.
- [`system_time` panics on a value from the device] → `Duration::try_from_secs_f64` and
  `checked_add` / `checked_sub`; a unit test passes NaN, both infinite values, `f64::MAX` and
  `f64::MIN`.
- [`system_time` loses precision] → an `f64` holds Apple times of this century to well under 1 µs;
  the round trip test uses whole seconds.
- [The chapter seek keeps a chain alive that should end] → `seek` ends the chain when the item is
  not paused or the rule does not apply, and the end guard of the seek ends it on failure.
- [A PIN in logs] → `is_valid_pin` logs nothing.

## Migration Plan

Verification: `paused_chapter_seek_starts_chain` in `crates/ratv/tests/mrp.rs` against the fake
MRP device (features `companion` and `mrp`; fails without the fix), unit tests `cocoa_epoch`,
`system_time_is_the_inverse` and `system_time_out_of_range` in `crates/ratv-codec/src/time.rs`,
the doc tests of `system_time` and `is_valid_pin`, the unit test `pin_rule` in
`crates/ratv/src/lib.rs`, and the existing `position_at` tests of `ratv-mrp` and
`ratv-companion`. Built with all features and with the feature sets of the project context. No
fuzz target: no parser changes. No allocation test: no hot path changes, and the new functions do
not allocate. No test with a real Apple TV: the messages on the wire do not change (proposal.md).

## Open Questions

None.
