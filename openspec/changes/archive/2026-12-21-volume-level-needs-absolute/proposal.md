# Proposal

## Why

With audio over HDMI-CEC, the Apple TV reports volume control as available, but it cannot report
or set a level: the capability flags are 1 (Relative only), and the level stays at 0.0 also when
the volume changes. `Volume::level` then reads `Some(0.0)`, so an app shows 0 as if it were the
real level. The entry of the device itself in `Volume::outputs` shows the same 0.0. The volume
keys still work.

The capability flags are a raw `i32`, and the comment that describes their bits in the `.proto`
file has the wrong layout (1 Mute, 2 Relative, 4 Absolute, 8 Adjustment). The comment comes from
bunatv and is copied into the rustdoc of the generated code. Apple MediaRemote and pyatv use
1 Relative, 2 Absolute, 4 Adjustment, 8 Mute. The capture below fits this layout: flags 1, the
volume keys work, and no level. With the wrong layout, a caller cannot tell which bit means that
the device has a level.

## What Changes

- **BREAKING**: `Volume::capabilities` is `Option<VolumeCapabilities>`, not `Option<i32>`.
  `VolumeCapabilities` is a new newtype in `ratv-mrp` with a public raw field and the constants
  `RELATIVE` (1), `ABSOLUTE` (2), `ADJUSTMENT` (4) and `MUTE` (8). `ratv::mrp` re-exports it.
- `Volume::level` is `None` when the device sent capability flags without `ABSOLUTE`. The volume
  of the entry of the device itself in `Volume::outputs` is `None` then too. When the device sent
  no capability flags, both are kept as today.
- The bit layout and the example values in `VolumeControlAvailabilityMessage.proto` are fixed, and
  the generated code is made again, so the rustdoc of
  `ratv_mrp::proto::VolumeControlAvailabilityMessage::volume_capabilities` is right.
- `set_volume`, `set_muted` and `set_output_volume` do not change.

Protocol messages: MRP `VolumeControlAvailabilityMessage`,
`VolumeControlCapabilitiesDidChangeMessage`, `GetVolumeControlCapabilitiesResultMessage` and
`UpdateOutputDeviceMessage` (`volumeCapabilities`) for the flags; `VolumeDidChangeMessage`,
`GetVolumeResultMessage` and `UpdateOutputDeviceMessage` (`volume`) for the level. Device
evidence: AppleTV18,1, tvOS 27.3, audio over HDMI-CEC, on 2026-12-21: available true, flags 1,
level 0.0 that never changed. The device test in tasks.md checks the change on the same setup.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `volume-and-outputs`: the capability flags are a typed flag set; the level and the volume of
  the device's own output entry are `None` without the Absolute flag; the protocol crate
  requirement refers to every rule of the capability.

## Impact

- Code: `crates/ratv-mrp/src/volume.rs` (`Volume`, `VolumeState`, new `VolumeCapabilities`),
  `crates/ratv-mrp/src/lib.rs` and `crates/ratv/src/mrp.rs` (re-exports).
- Proto comment and generated code: `crates/ratv-mrp/proto/messages/audio/VolumeControlAvailabilityMessage.proto`,
  `crates/ratv-mrp/src/generated.rs` (doc lines only).
- Tests: unit tests in `crates/ratv-mrp/src/volume.rs`, the allocation test in
  `crates/ratv-mrp/tests/allocations.rs`, `crates/ratv/tests/mrp.rs`, the fuzz target
  `fuzz/fuzz_targets/mrp.rs`.
- Examples: `remote.rs`, `volume_probe.rs`.
- `CHANGELOG.md`.
