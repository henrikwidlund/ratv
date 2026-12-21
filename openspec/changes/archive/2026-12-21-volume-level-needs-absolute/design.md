# Design

## Context

Current State Analysis at commit `6ad9cbc`:

- `Volume` (`crates/ratv-mrp/src/volume.rs:14`) has `level` (`volume.rs:18`) and
  `capabilities: Option<i32>` (`volume.rs:24`). The rustdoc of `capabilities` says only
  "Capability flags as sent by the device". `ratv::mrp` re-exports `Volume`
  (`crates/ratv/src/mrp.rs:38`).
- `VolumeState::set_device` (`volume.rs:88`) puts the device itself first in `outputs` when it
  leads its group and is not a proxy player (`volume.rs:94`).
- `VolumeState::apply` (`volume.rs:124`) updates the state from one message. `level` is set in
  three places: `VolumeDidChangeMessage` (`volume.rs:135`), `GetVolumeResultMessage`
  (`volume.rs:167`) and `update_output_devices` (`volume.rs:190`, level at `volume.rs:218`). The
  volume of an output entry is set in two places: `volume.rs:138` and `volume.rs:204`. At the end of `apply`,
  one rule sets `level` and `muted` to `None` when `available` is `Some(false)` (`volume.rs:175`).
- The flags come from `set_capabilities` (`volume.rs:225`) for the three capability messages, and
  from `update_output_devices` (`volume.rs:221`). All of them run inside `apply`.
- The comment in `crates/ratv-mrp/proto/messages/audio/VolumeControlAvailabilityMessage.proto:18`
  gives 1 Mute, 2 Relative, 4 Absolute, 8 Adjustment, and wrong example values. prost copies it
  into the rustdoc of `crates/ratv-mrp/src/generated.rs:2558`.
- Users of the raw value: `crates/ratv/tests/mrp.rs:176`, `crates/ratv/examples/remote.rs:646`,
  `crates/ratv/examples/volume_probe.rs:90`.
- `MediaControlFlags` (`crates/ratv-companion/src/message.rs:384`) is the pattern for a flag set:
  `pub struct MediaControlFlags(pub u32)`, typed constants, `contains`, `is_empty`, `BitOr`.
- Device capture (AppleTV18,1, tvOS 27.3, HDMI-CEC audio, 2026-12-21): available true, flags 1,
  level 0.0 that did not change after volume keys, one output entry.

## Goals / Non-Goals

**Goals:**
- The capability flags are a typed flag set (ADR 0040).
- `level` and the volume of the device's own output entry are `None` when the last flags do not
  contain `ABSOLUTE`.
- The proto comment and its generated rustdoc give the right bit layout.

**Non-Goals:**
- `set_volume`, `set_muted` and `set_output_volume` do not change (owner, 2026-12-21).
- `muted` does not depend on `MUTE`.
- The volume of other output devices does not change.
- Relative volume and fades (ADR 0041).

## Decisions

- `VolumeCapabilities(pub i32)` in `volume.rs`, re-exported by `ratv-mrp` and `ratv::mrp`, with
  the same derives and methods as `MediaControlFlags` (`contains`, `is_empty`, `BitOr`). `i32`
  because the wire field is `int32`. The raw field keeps bits that have no constant.
  Alternative: keep `i32` and a private bit constant. Rejected by the owner: ADR 0040 asks for a
  type once the meaning is known.
- `level`: extend the rule at the end of `apply`: when `capabilities` is `Some(c)` and
  `!c.contains(ABSOLUTE)`, set `level` to `None`. The rule runs after every message, so a later
  volume message does not bring 0.0 back, and `levels()` compares old and new, so the return value
  stays right. Alternative: check the flag in each of the three level sites. Rejected: three places
  for one rule, and the `available` rule already lives at the end of `apply`.
- Own output entry. These invariants are the contract; the unit tests and the fuzz target check
  them for every message order:
  1. When the device itself is `outputs[0]` and `capabilities` is `Some(c)` with
     `!c.contains(ABSOLUTE)`, the volume of that entry is `None` after every `apply`.
  2. The mute state of that entry is set as today.
  3. `apply` returns true exactly when a field of `Volume` changed, so the same message applied twice
     returns false the second time.

  Mechanics that meet them: `update_output_devices` first takes the fields of the output UID entry
  (`volume.rs:208` to `volume.rs:221`), then runs the output loop (`volume.rs:198`), so the loop
  sees the flags of the same message. Both output sites (`volume.rs:138`, `volume.rs:204`) skip
  only the volume of the own entry when invariant 1 holds, so they mark no change for it. One
  private method runs after every message: it clears the volume of the own entry when invariant 1
  holds and returns true only if the entry had a volume. `apply` adds its result to the output
  change flag. The method covers flags that arrive after a volume and a `set_device` that makes
  the device `outputs[0]`.
- `VolumeState` keeps a private `bool` that says whether `outputs[0]` is the device itself:
  `is_group_leader == Some(true) && is_proxy_group_player != Some(true) &&
  own_output_uid(info).is_some()`. `set_device` computes it before its `same_outputs` early
  return. With a proxy player or without an own UID, `outputs[0]` is a grouped device and keeps
  its volume. No allocation.
- When `capabilities` is `None`, the level is kept. Devices that send no flags work as today.
- When the flags later get `ABSOLUTE`, `level` stays `None` until the device sends a volume, as for
  the `available` rule. No device capture shows this case, so nothing more is planned.

Public API, **breaking**: the type of `Volume::capabilities` changes.

```rust
// ratv_mrp, re-exported by ratv::mrp:
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VolumeCapabilities(pub i32);

impl VolumeCapabilities {
    pub const RELATIVE: Self = Self(0x1);
    pub const ABSOLUTE: Self = Self(0x2);
    pub const ADJUSTMENT: Self = Self(0x4);
    pub const MUTE: Self = Self(0x8);
    pub const fn contains(self, flags: Self) -> bool;
    pub const fn is_empty(self) -> bool;
}
impl std::ops::BitOr for VolumeCapabilities { type Output = Self; /* ... */ }

pub struct Volume {
    pub level: Option<f32>,
    pub capabilities: Option<VolumeCapabilities>,
    // other fields unchanged
}
```

```rust
let volume = tv.volume().ok_or("no MRP")?.borrow().clone();
match volume.level {
    Some(level) => show_slider(level),
    None => show_buttons_only(), // for example HDMI-CEC audio
}
```

Bounds: none new.

## Risks / Trade-offs

- [A device sends flags without `ABSOLUTE` but has a real level] → The level is hidden. Apple
  MediaRemote and pyatv tie the level to this bit. The raw flags stay in `capabilities`.
- [A caller reads `None` as "not yet known"] → The rustdoc of `level` names both cases.
- [`apply` returns true with no change] → `mrp::Client` compares the value before it publishes,
  so the receiver does not wake, but it costs one clone of `Volume`. Invariant 3, the unit tests
  and the fuzz target check the return value.
- [Callers that read the raw `i32` break] → The change is marked **BREAKING** in the proposal and
  in `CHANGELOG.md`; the raw value is `capabilities.map(|c| c.0)`.

## Migration Plan

Verification: unit tests in `crates/ratv-mrp/src/volume.rs`, the allocation test in
`crates/ratv-mrp/tests/allocations.rs`, the test against the fake device in
`crates/ratv/tests/mrp.rs`, the fuzz target `fuzz/fuzz_targets/mrp.rs`, built with the default
features and the feature sets of the project context, and a test with a real Apple TV with
HDMI-CEC audio: `volume_probe` `state` shows `level None`, `available Some(true)`, flags with raw
value 1, the own output entry with volume `None`; after the volume keys the TV or AV receiver shows
the change, and the probe still shows `level None`.
