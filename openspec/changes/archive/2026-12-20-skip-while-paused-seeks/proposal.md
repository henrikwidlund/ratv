# Proposal

## Why

In the Apple TV app on tvOS 27.2.1, a skip after a pause does nothing: the device answers, but the
position does not move. This holds for the MRP skip, the Companion skip and the Right key. Skips
that follow less than about 4 s apart show no new position while paused, so a held skip button and
fast taps seem to do nothing; at play, the video jumps by all of them. A seek always moves, also as
the first command after a pause. A caller of `AppleTv::skip` cannot see that the skip was dropped.

## What Changes

- New option `ClientOptions::seek_skips_while_paused`, on by default.
- While the item is paused, its position is known, MRP is open and the app lists
  `SeekToPlaybackPosition`, `AppleTv::skip` seeks to the position plus the seconds, at least 0 and
  at most a known length. Apps in `skip_only_apps` keep the skip: a seek did not keep the position
  in Disney+.
- Skips that follow each other fast build on the target of the last seek, because the device
  reports a seek up to about 1 s later. `AppleTv::seek` while paused is part of such a chain too.
- Calls that can move the position and a seek that fails end the chain. The spec delta has
  the full list.

Not a breaking change: `ClientOptions` is `#[non_exhaustive]`, so the new field is additive.
The default changes how `skip` acts while paused; the option turns it off.

Protocol messages: MRP `SendCommand` with `SeekToPlaybackPosition` instead of `SkipForward`,
`SkipBackward` or the Companion `SkipBy` media control. Measured on tvOS 27.2.1 in the Apple TV
app by the uc-intg-appletv driver, which also checked the rule there.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `playback-control`: `skip` seeks while paused, and fast skips while paused build on the last seek.
- `apple-tv-handle`: `from_clients` and `connect_missing` use and keep all options that
  `playback-control` names, not a list of names.

## Impact

- Code: `crates/ratv/src/apple_tv.rs` (`skip`, `seek`, key and playback calls), a new module
  `crates/ratv/src/paused_skips.rs`, `crates/ratv/src/options.rs`.
- Tests: unit tests in `paused_skips.rs`, tests against the fake MRP device in
  `crates/ratv/tests/mrp.rs`.
- Docs: rustdoc of `AppleTv::skip`, `AppleTv::seek` and the option, `crates/ratv/README.md`,
  `CHANGELOG.md`, new ADR.
