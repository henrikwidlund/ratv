# Tasks

## 1. Code and docs

The unit tests of this phase are in phase 2. Phase 2 depends on phase 1.

- [x] 1.1 Add `VolumeCapabilities` to `crates/ratv-mrp/src/volume.rs` (constants, `contains`, `is_empty`, `BitOr`, rustdoc for each item); re-export it from `ratv-mrp` and `ratv::mrp`
- [x] 1.2 **BREAKING**: `Volume::capabilities` is `Option<VolumeCapabilities>`; rustdoc of `capabilities`, `level` and `OutputDevice::volume` names the `None` cases
- [x] 1.3 `VolumeState::apply` meets the level rule and the three own-entry invariants of design.md, with the mechanics named there (output UID fields before the output loop; the output sites skip only the volume of the own entry; one private method after every message); `VolumeState` tracks whether `outputs[0]` is the device itself, as design.md defines it; the code comment of the rule names tvOS 27.3 and HDMI-CEC audio (ADR 0039)
- [x] 1.4 Fix the bit layout and the example values in `crates/ratv-mrp/proto/messages/audio/VolumeControlAvailabilityMessage.proto`; run `cargo run -p proto-gen`; only doc lines of `generated.rs` change, `payloads.rs` stays the same
- [x] 1.5 Update `crates/ratv/examples/remote.rs` and `crates/ratv/examples/volume_probe.rs`; the probe also prints the volume of each output entry

## 2. Tests

- [x] 2.1 Unit test in `volume.rs`: flags 1 with available true, then a volume of 0.0, gives `level` `None`; fails without 1.3
- [x] 2.2 Unit test: a level of 0.0 first, then flags 1: `apply` returns true and `level` is `None`; with the device leading its group, its own entry volume 0.0 becomes `None` too, and the same flags again return false; the same when the flags come from `UpdateOutputDeviceMessage`, also one that carries the flags and a volume 0.0 together; flags 1, then one `UpdateOutputDeviceMessage` with flags 3 and own volume 0.4, applied twice: the second returns false; fails without 1.3
- [x] 2.3 Unit test: the device leads its group, flags 1, a volume change for its UID: the own output entry has volume `None`, other entries keep theirs; the same `VolumeDidChangeMessage` again and the same `UpdateOutputDeviceMessage` again return false; the own entry mute still updates; with a proxy player and without an own UID, the first grouped entry keeps its volume; fails without 1.3
- [x] 2.4 Unit test: flags 1, then flags 3, then a volume of 0.4 gives `Some(0.4)`; no flags and a volume of 0.4 gives `Some(0.4)`
- [x] 2.5 Unit test of `VolumeCapabilities`: `contains`, `is_empty`, `|`, and a raw value with unknown bits
- [x] 2.6 `crates/ratv/tests/mrp.rs:176` and the unit tests in `volume.rs` that compare `capabilities` use the new type
- [x] 2.7 Fuzz target `fuzz/fuzz_targets/mrp.rs`: after `apply`, flags without `ABSOLUTE` mean `level` is `None`; the target keeps the last `DeviceInfoMessage`, and when it makes the device `outputs[0]` (leader, not a proxy, own UID set), flags without `ABSOLUTE` mean `outputs[0].volume` is `None`; for invariant 3 the target clones `Volume` before `apply` and asserts that the return value equals `volume() != before`, and keeps the check that a second apply returns false
- [x] 2.8 Allocation test in `crates/ratv-mrp/tests/allocations.rs`: a leader device info, level `Some(0.5)` and own entry volume `Some(0.5)` with no flags, then measure `apply` of a flags-1 message; assert the level and the own entry volume change to `None` and the count equals the decode count

## 3. Release notes and checks

- [x] 3.1 `CHANGELOG.md` entries under Unreleased, the type change marked **BREAKING**; the pull request describes the break
- [x] 3.2 Run the verification lines of the project context
- [x] 3.3 Test with a real Apple TV with HDMI-CEC audio: `volume_probe` `state` shows `level None`, `available Some(true)`, flags raw value 1, the own output entry with volume `None`; after `up` and `down` the TV or AV receiver shows the volume change, and the probe still shows `level None`; name the model and tvOS version in the pull request
- [x] 3.4 `npx -y @fission-ai/openspec@2.4.1 validate volume-level-needs-absolute --strict --no-interactive` passes
