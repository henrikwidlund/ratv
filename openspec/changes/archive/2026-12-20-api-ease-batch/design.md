# Design

## Context

Current State Analysis at commit `efffe81`:

- `ratv::Siri::send` (`crates/ratv/src/siri.rs:68`) takes `impl Into<Bytes>`. Over Companion it
  calls `companion::Siri::send(&packet.into())` (`siri.rs:70`), which copies the slice into its
  buffer (`crates/ratv/src/companion/siri.rs:146`). Over MRP it passes the packet on to
  `mrp::Siri::send` (`crates/ratv/src/mrp.rs:144`), which keeps it without a copy. No
  allocation test measures `ratv::Siri::send`. Callers: `crates/ratv/examples/remote.rs:189`,
  the README Siri example, and tests in `crates/ratv/tests/companion.rs` and
  `crates/ratv/tests/mrp.rs`.
- `run` in `crates/ratv/src/discovery.rs:116` returns an empty list at once only for empty
  `targets`. With empty `services` it binds, sends queries with no questions and waits for the
  timeout.
- `MediaControlFlags` (`crates/ratv-companion/src/message.rs:384`) has 9 `u32` constants
  (`message.rs:388`) and `contains(self, flag: u32)` (`message.rs:400`). Users of the constants:
  the unit test `events` (`message.rs:1368`). Other code uses only `MediaControlFlags(bits)`.
- `mrp::NowPlaying::position(now: f64)` (`crates/ratv-mrp/src/player.rs:264`) and
  `companion::NowPlaying::position(now: f64)` (`crates/ratv-companion/src/now_playing.rs:190`)
  take MRP time. `cocoa_time` exists only in `ratv-mrp` (`player.rs:116`).

## Goals / Non-Goals

**Goals:**
- One slice type for `ratv::Siri::send`, with no allocation over Companion.
- No wait for a scan that cannot find a device.
- Typed media control flags.
- The position at a system time on both `NowPlaying` types.

**Non-Goals:**
- A change to `mrp::Siri::send` or `companion::Siri::send`.
- A `cocoa_time` in `ratv-companion`: the conversion stays private there.

## Decisions

- **Siri send:** `pub async fn send(&mut self, packet: &[u8]) -> Result<(), Error>`. Over MRP,
  `Bytes::copy_from_slice`: two allocations per packet, the copy and the reference count that
  `bytes` adds when the send shares the packet, about 100 a second. Alternative: keep
  `impl Into<Bytes>` and add a second call for slices. Rejected: two calls for one job. A caller
  that needs MRP without a copy uses `mrp::Siri::send`.
- **Empty services:** the check joins the empty targets check, before the bind.
- **Flags:** `pub const PLAY: Self = Self(0x0001)` and so on, `contains(self, flags: Self)`, and
  `impl BitOr for MediaControlFlags`. Code that writes `contains(MediaControlFlags::A |
  MediaControlFlags::B)` still compiles. Code that uses a constant as `u32` does not.
- **position_at:** `pub fn position_at(&self, time: SystemTime) -> Option<f64>` calls
  `position` with the MRP time of `time`. MRP uses `cocoa_time`; Companion has a private copy of
  the conversion with the same epoch. Not `const`: `SystemTime` math is not `const`.

Public API:

```rust
// ratv
impl Siri {
    pub async fn send(&mut self, packet: &[u8]) -> Result<(), Error>; // BREAKING
}
// ratv_companion::message
impl MediaControlFlags {
    pub const PLAY: Self; // BREAKING: was u32; the same for the other 8
    pub const fn contains(self, flags: Self) -> bool; // BREAKING: was u32
}
impl std::ops::BitOr for MediaControlFlags { type Output = Self; }
// ratv_mrp::player and ratv_companion::now_playing
impl NowPlaying {
    pub fn position_at(&self, time: SystemTime) -> Option<f64>;
}
```

```rust
async fn example(siri: &mut ratv::Siri, np: &ratv::mrp::NowPlaying) -> Result<(), ratv::Error> {
    siri.send(&[0u8; 40]).await?;
    let _ = np.position_at(std::time::SystemTime::now());
    Ok(())
}
```

Bounds: none new.

## Risks / Trade-offs

- [MRP Siri allocates twice per packet] → about 100 small allocations a second while the user
  speaks; `mrp::Siri::send` with a shared `Bytes` has no copy. The MRP allocation test fixes the
  count at 2.
- [Companion `send` allocates after its buffers have grown] → the Companion allocation test
  measures sends that send no event and expects 0.
- [Breaking public API] → no release yet; `CHANGELOG.md` marks both breaks.
- [A Companion copy of the MRP epoch drifts] → a unit test checks it against the Unix time of
  2001-01-01.

## Migration Plan

Callers of `ratv::Siri::send` pass a slice: `siri.send(&packet)`. Callers that pass a `u32`
constant to `contains` pass the `MediaControlFlags` constant, which is the same text in most code.

Verification: `apple_tv_siri_send_allocations` in `crates/ratv/tests/companion.rs` (features
`companion,mrp`) and `crates/ratv/tests/mrp.rs`, `no_services_returns_at_once` in
`crates/ratv/src/discovery.rs`, `events` in `crates/ratv-companion/src/message.rs`,
`position_at` in `crates/ratv-mrp/src/player.rs`, the `position_at` measure in
`crates/ratv-mrp/tests/allocations.rs`, and `full_then_partial` in
`crates/ratv-companion/src/now_playing.rs`. All built with all features and with the feature
sets of the project context. No test with a real Apple TV: no message on the wire changes.

## Open Questions

None.
