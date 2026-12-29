# Proposal

## Why

The weekly fuzz job runs each target for 60 s with no stored corpus. The change
`fuzz-reach-more-targets` left these gaps open. Measured on 2026-12-29 (design.md "Context"):

- `challenge`: no input passes the check of the `Digest` scheme. The reader of the parameters and
  the code that answers a challenge never run.
- `hap`: about 78 runs per second. An input with bit 2 of the mode takes about 33 ms, because the
  target runs the SRP step on both sides for each input. The checks of the signature in
  pair-setup M6 and in pair-verify M2 are never reached.
- `archive`: no input is a now playing archive or an info dictionary with
  `TVRAdditionalMetadata`. Their readers never get a member. The built text field archive does
  not check `title`, and builds no member behind UID 0.
- `mrp`: 153 of the 208 counted lines of the volume state are not reached. A fault as the one of
  `78f190b` (a NaN tint color counted as a change on each update) is not found by a check.

So a fault in this code does not show in the weekly run. ADR 0049 says how to fix it: the target
builds the parts of the input that a short run does not find.

## What Changes

- The `challenge` target reads each input a second way: the target builds a header value with
  the scheme and a list of parameters.
- The `hap` target runs pair-setup up to M4 one time and keeps the result. Each input with bit 2
  starts from it. A new mode bit lets the device of the target make the real M6 and the real
  pair-verify M2, so the code after the signature checks runs.
- `ratv-hap`, feature `accessory` (test helpers): one new function that gives the client state
  after M4 for a known session key. The `hap` target needs it to start from the kept result.
- The `archive` target builds the now playing archive and the info dictionary of MRP, and checks
  the values that the readers give. The exact mode of the text field archive also checks `title`
  and builds members behind UID 0.
- The `mrp` target gets two shape bits. One builds a client message with all fields and applies
  it two times: the second time must not change the version. The other builds a device info
  frame and volume frames. The frame loop gets one new check: the same path bytes mean the same
  version.
- Each target keeps the reads of the input that it has today.
- The reach of each new check is proved as ADR 0050 says: 5 runs.

Not a breaking change. The new function is behind the feature `accessory` and takes nothing away.
`CHANGELOG.md` gets one entry for it.

Protocol messages: none are added or changed. The targets build the `WWW-Authenticate` value of
an RTSP 401 response, HAP pair-setup M6 and pair-verify M2, the Companion event
`NowPlayingInfo`, and the MRP messages `DeviceInfoMessage`, `VolumeDidChangeMessage`,
`VolumeMutedDidChangeMessage`, `VolumeControlAvailabilityMessage`,
`VolumeControlCapabilitiesDidChangeMessage`, `UpdateOutputDeviceMessage`, the three volume
result messages and `SetNowPlayingPlayerMessage`, in the forms that the library reads today. No
tvOS version is needed and no test with a real Apple TV: nothing on the wire changes.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `quality-gates`: the fuzz targets `challenge`, `hap`, `archive` and `mrp` build more parts of
  their input that a short run does not find.

## Impact

- Fuzz crate: `fuzz/fuzz_targets/challenge.rs`, `fuzz/fuzz_targets/hap.rs`,
  `fuzz/fuzz_targets/archive.rs`, `fuzz/fuzz_targets/mrp.rs`.
- Library: `crates/ratv-hap/src/accessory.rs` (feature `accessory`), with a unit test.
- `CHANGELOG.md`: one entry.
- Specs: `openspec/specs/quality-gates/spec.md` when the change is archived.
- Docs, CI: none. The weekly run takes the same time.
- Not in this change: a proof on Linux, and the target `opack`, which was measured and needs
  nothing.
