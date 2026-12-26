# Spec Delta

## MODIFIED Requirements

### Requirement: Set the volume
`AppleTv::set_volume(volume)` SHALL fail with `Error::InvalidArgument(Argument::Volume)` for NaN,
and limit other values to 0.0 to 1.0, with -0.0 as 0.0. The order of the checks and the protocol
are in `apple-tv-handle`. Over MRP, `Ok` SHALL mean only that the message was queued.

#### Scenario: Over MRP
- **WHEN** both protocols are open and the caller sets the volume to 0.4
- **THEN** the device gets an MRP `SetVolumeMessage` with volume 0.4 and the output UID of the device

#### Scenario: Over Companion
- **WHEN** MRP is closed, Companion is open and the caller sets the volume to 2.0
- **THEN** the device gets the Companion media control command 6 with the volume 1.0

### Requirement: Companion volume
`companion::Client::volume` SHALL send the Companion media control command 5 and return the
volume of the answer, limited to 0.0 to 1.0: `MessageKeyVolume`, or `_vol` when that key is
missing (the forms are in `playback-control`). A missing value, or one that is not finite or too large for a 32-bit
float, SHALL fail with a Companion error. `companion::Client::set_volume` SHALL follow the
argument rules of `AppleTv::set_volume`.

#### Scenario: Value not finite
- **WHEN** the device answers with a volume that is too large for a 32-bit float
- **THEN** `volume` fails with a Companion error

#### Scenario: The status form
- **WHEN** the connection uses the status form and the device answers command 5 with `MessageKeyVolume` 0.5
- **THEN** `volume` returns 0.5, and the device got `MediaControlCommand` with `MediaControlCommand` 5

#### Scenario: Set in the status form
- **WHEN** the connection uses the status form and the caller calls `companion::Client::set_volume(0.4)`
- **THEN** the device gets `MediaControlCommand` with `MediaControlCommand` 6 and `MessageKeyVolume` 0.4

#### Scenario: The legacy form
- **WHEN** the connection uses the legacy form and the device answers command 5 with `_vol` 0.5
- **THEN** `volume` returns 0.5, and the device got `_mcc` 5

### Requirement: Companion volume messages of the protocol crate
In `ratv-companion`, `volume_response` SHALL read `MessageKeyVolume`, else `_vol`. It SHALL fail
when neither is there or the value is not finite, and SHALL NOT limit the value.
`MediaControl::SetVolume` sends its value as is; see `playback-control`.

#### Scenario: Reply not limited
- **WHEN** the device answers `GetVolume` with `_vol` 1.5
- **THEN** `volume_response` of `ratv-companion` returns 1.5 and `companion::Client::volume` returns 1.0

#### Scenario: Both keys
- **WHEN** an answer has `MessageKeyVolume` 0.5 and `_vol` 0.25
- **THEN** `volume_response` returns 0.5

#### Scenario: The first key is not finite
- **WHEN** an answer has `MessageKeyVolume` NaN and `_vol` 0.25
- **THEN** `volume_response` fails
