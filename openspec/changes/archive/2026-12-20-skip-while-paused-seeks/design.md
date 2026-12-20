# Design

## Context

Current State Analysis at commit `e98d9a0`:

- `AppleTv::skip` (`crates/ratv/src/apple_tv.rs:1183`) checks the value, waits for the command
  list, and seeks only when the app does not list the skip command but lists seeking
  (`seek_instead`, `apple_tv.rs:1219`). Otherwise it sends the MRP skip, or the Companion
  `SkipBy` media control. `AppleTv::seek` (`apple_tv.rs:1174`) sends the MRP seek.
- `state` (`apple_tv.rs:988`) gives the merged playback state. `seek_instead` reads the position
  from the MRP now playing with `NowPlaying::position` (`crates/ratv-mrp/src/player.rs:264`).
- `Policy` (`apple_tv.rs:294`) holds `state_wait` and `skip_only_apps` from `ClientOptions`
  (`crates/ratv/src/options.rs:82`, `:95`). `Scrubs` (`apple_tv.rs:343`) is state that the clones
  of a handle share through an `Arc`; `connect_missing` makes a new one for a new MRP connection
  (`apple_tv.rs:590`).
- Calls that can move the position: `playback` (`apple_tv.rs:1007`, used by `play`, `pause`,
  `next`, `previous`, `stop` and `end_scrub`), `toggle` (`:1033`), `play_pause` (`:1088`),
  `begin_scrub` (`:1300`), `chapter` (`:1447`), `play_queue_item` (`:1505`), `set_playback_rate`
  (`:1536`). Key calls go through `key_route` (`:729`): `press`, `double_tap`, `hold`,
  `key_down`, `key`, and through them `app_switcher`, `context_menu` and `control_center`. Touch
  calls: `swipe` (`:1643`) and `tap` (`:1655`).
- Device facts (uc-intg-appletv driver, tvOS 27.2.1, Apple TV app, skip interval 10 s): after a
  pause, the first skip is dropped (MRP skip, Companion skip and the Right key). Skips that follow
  less than about 4 s apart show no new position while paused; at play, the video jumps by all of
  them. A seek always moves and ends this. A seek shows in the
  position report after up to about 1 s. After a skip or seek that moves, the app sometimes starts
  playback, also after a plain skip. Disney+ did not keep the position after a seek. The driver
  checked the same rule in its own code on the device: one skip moved +10 s, three skips 200 ms
  apart moved +30 s.

## Goals / Non-Goals

**Goals:**

- A skip while paused moves the position, also when the caller sends it held or tapped fast.

**Non-Goals:**

- Skips while playing: they work, and a seek while playing pauses the video in the Apple TV app.
- Playback that the app starts after a skip or seek while paused. The plain skip does it too; the
  rustdoc says so.
- `begin_fast_forward` and `begin_rewind`: they keep their own rules. When they skip instead,
  they use `skip`, so the rule of this change applies there too.

## Decisions

- **The rule lives in `AppleTv::skip`,** before `seek_instead`, because only `AppleTv` sees the
  merged state, the MRP position and the command list together. `mrp::Client::skip` and the
  Companion media control stay plain. Alternative: leave it to each caller. Rejected: every
  caller would need the same chain and the same device knowledge (ADR 0023 lets the library
  handle a quirk that a device showed).
- **Seek only while paused,** and only with a known position, open MRP, a listed
  `SeekToPlaybackPosition`, an app outside `skip_only_apps` and the option on. The state is the
  merged state, as `play_pause` uses. Position, length and item come from the MRP now playing,
  as `seek_instead` uses.
- **Clamp the target** to at least 0, and to at most the length when it is known and above 0.
- **A chain builds on the last target.** One `Option<Chain>` per handle, in a new module
  `paused_skips.rs`, behind a `std::sync::Mutex` that the clones of a handle share through an
  `Arc`. `connect_missing` with a new MRP connection makes a new one, as for `Scrubs`. The lock
  is never held across an `.await`; a poisoned lock is used as is. `Chain` holds the last target,
  the lowest and highest of the start position and all targets, the time of the last seek
  (`tokio::time::Instant`, so tests with paused time can move it) and a 64-bit hash of the app,
  the content id and the title of the item. The hash uses `std::hash::DefaultHasher` and does
  not allocate.
- **When a skip builds on the chain:** within 3 s of the last seek, with the same item hash, and
  with the reported position from `low - 0.5 s` to `high + 0.5 s`. A report in that range can be
  an older seek of the chain that the device reports late. Otherwise the skip starts a new chain
  from the report. A skip that does not seek ends the chain.
- **`AppleTv::seek`** adds its target, clamped as for a skip, to the chain as a skip does (the
  range of a live chain is kept, as the device can still report an earlier target), while the
  rule could apply (paused, position known, MRP open, `SeekToPlaybackPosition` listed, option on,
  app outside `skip_only_apps`), else it ends the chain. So a skip right after a seek builds on
  the seek target.
- **A failed or canceled seek ends the chain:** the seek may not have been sent. A guard ends
  the chain when the future of the seek is dropped before it returns `Ok`.
- **Explicit ends:** `key_route` (so all key calls), `swipe`, `tap`, `playback`, `toggle`,
  `play_pause`, `begin_scrub` when it starts a scrub (a skip instead keeps the chain, as `skip`
  does), `chapter`, `play_queue_item` and `set_playback_rate`. `pause` ends it when it sends a
  command through `playback`; that is harmless, as the next skip then starts from the report.
  Calls that cannot move the position keep it, for example volume, languages, shuffle and repeat.
- **Log:** one `debug` line `skip while paused: seek` with the seconds and the target, inside the
  span of the caller, as the play/pause line in `leave_screensaver`. Positions are not personal
  data (ADR 0036).

Public API, additive:

```rust
#[non_exhaustive]
pub struct ClientOptions {
    // ...
    /// Used by `AppleTv`: while paused, `skip` seeks. On by default.
    pub seek_skips_while_paused: bool,
}

let mut options = ClientOptions::default();
options.seek_skips_while_paused = false; // Always send the skip.
```

Bounds: one `Chain` per handle. It is used for 3 s after its last seek (`CHAIN_TIME`), with a
report tolerance of 0.5 s (`REPORT_TOLERANCE`). After that the next skip starts from the report.
No queue, no task, no new wait.

Specs: the behavior is in the spec delta of `playback-control`. Exact times stay in the rustdoc.
The default of the option is in the same delta; the defaults requirement of
`connection-lifecycle` is already near the size limit and points to `playback-control`.

## Risks / Trade-offs

- [An app that does not drop skips after a pause] → It gets a seek, which moves the same way.
- [An app that starts playback after a seek while paused] → The Apple TV app does it sometimes,
  also after the plain skip. The rustdoc says so. The option turns the rule off.
- [The user moves the position with another remote within 3 s, inside the range of the chain]
  → The next skip builds on the last target. Bounded by the 3 s.
- [The item changes but keeps app, content id and title] → The range check and the 3 s bound it.
- [A seek that the device drops] → The chain grows for at most 3 s after the last skip, then the
  report is used again.
- [Two skips at the same time on clones] → Each takes the lock, so the second builds on the
  first target. The lock is not held while the seek is sent, so on a runtime with more threads
  the seeks can reach the device in the other order.
- [Allocation on the skip path] → None: the hash and the chain are plain values.

## Migration Plan

Verification: unit tests in `crates/ratv/src/paused_skips.rs` (target, clamp, chain, window,
time, item, end); tests against the fake MRP device in `crates/ratv/tests/mrp.rs` (one paused
skip seeks, three fast skips build on each other, a key or play call ends the chain, a failed
seek ends it, the option off sends the skip, a skip-only app sends the skip). Feature sets: the
default set and the CI feature loop. No parser change, so no fuzz target change.

Test with a real Apple TV: the uc-intg-appletv driver checked the same rule (target, clamp, 3 s
window, report range) in its own code on tvOS 27.2.1 in the Apple TV app: one paused skip moved
+10 s, three skips 200 ms apart moved +30 s. The driver runs this check again with this code.

## Open Questions

None.
