# Proposal

## Why

Some public calls are harder to use than they need to be:

- `Siri::send` takes `impl Into<Bytes>`, but over Companion it copies the packet anyway. A
  caller with a slice first makes a `Bytes`, which allocates, and then the packet is copied
  again. The three Siri send calls also take three different types.
- A scan with no service types sends empty queries and waits for the full timeout, though no
  device can answer. A scan with no targets already returns at once.
- The `MediaControlFlags` constants are `u32`. A caller can pass any `u32` to `contains`, and
  cannot store a constant as a `MediaControlFlags`.
- `position(now)` on both `NowPlaying` types takes MRP time. Each caller has to convert the
  system time with `cocoa_time`, and the Companion crate has no such call.

## What Changes

- **BREAKING**: `ratv::Siri::send` takes `&[u8]`. Over Companion the slice goes to
  `companion::Siri::send`; a send that sends no event allocates nothing once its buffers have
  grown. Over MRP the
  packet is copied into a new `Bytes`. `mrp::Siri::send` keeps `impl Into<Bytes>`.
- A scan with an empty `ScanOptions::services` returns an empty list at once, without a bind.
- **BREAKING**: the `MediaControlFlags` constants are `MediaControlFlags`, `contains` takes
  `MediaControlFlags`, and `MediaControlFlags` implements `BitOr`.
- New `position_at(SystemTime)` on `mrp::NowPlaying` and `companion::NowPlaying`.

There is no release yet, so the breaks affect only code that uses `main`.

Protocol messages: no change. Companion `_siA` events and MRP `SendVoiceInputMessage` carry the
same bytes. No test with a real Apple TV is needed.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `siri-voice-input`: `ratv::Siri::send` takes a slice.
- `device-discovery`: a scan with no services returns at once.
- `device-services`: the type of the media control flag constants.
- `mrp-now-playing`, `companion-now-playing`: `position_at`.

## Impact

- Code: `crates/ratv/src/siri.rs`, `crates/ratv/src/discovery.rs`,
  `crates/ratv-companion/src/message.rs`, `crates/ratv-mrp/src/player.rs`,
  `crates/ratv-companion/src/now_playing.rs`, `crates/ratv/examples/remote.rs`,
  `crates/ratv/examples/mrp.rs`, the Siri example
  in `README.md` and `crates/ratv/README.md`.
- Tests: `apple_tv_siri_send_allocations` in `crates/ratv/tests/companion.rs` and
  `crates/ratv/tests/mrp.rs`, `position_at` in `crates/ratv-mrp/tests/allocations.rs`, unit
  tests in the changed files.
- Docs: `CHANGELOG.md`.
