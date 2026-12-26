# volume-and-outputs Specification

## Purpose

Lets a caller read and set the volume and mute state of an Apple TV, and read and change the AirPlay
output devices of its group. Which protocol each call needs, and the error without it, is in
`apple-tv-handle`.

## Requirements

### Requirement: Volume state on a channel
`AppleTv::volume` and `mrp::Client::volume` SHALL give a `watch` receiver with the level, the mute
state, whether the device can change the volume (false, for example, with HDMI audio without CEC),
the capability flags as the device sent them, and the output devices. What the receiver does when
MRP closes is in `connection-lifecycle`.

#### Scenario: Volume from the device
- **WHEN** the device reports a volume of 0.4 and that it is not muted
- **THEN** the receiver value has `level` `Some(0.4)` and `muted` `Some(false)`

### Requirement: Volume values from the device are limited
A level from the device SHALL be limited to 0.0 to 1.0, and -0.0 SHALL become 0.0. A level that is
not finite SHALL NOT be taken; the old level stays. When the device reports that it cannot change
the volume, the level and the mute state SHALL be `None`.

#### Scenario: Level above 1
- **WHEN** the device reports a volume of 1.7
- **THEN** the level is 1.0

#### Scenario: No volume control
- **WHEN** the device reports that volume control is not available
- **THEN** the level and the mute state are `None` and `available` is `Some(false)`

### Requirement: Volume messages are for the device's output UID
Volume messages SHALL use the output UID of the device: the cluster id when the device is in a
group, else its device UID. A volume or mute change for another UID SHALL NOT change the level or
mute state of the device. A change without a UID SHALL count for the device.

#### Scenario: Change of another device
- **WHEN** the device sends a volume change for the UID of a speaker in its group
- **THEN** the level of the device stays and the volume of that output device changes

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

### Requirement: Volume calls fail when the device cannot change the volume
`AppleTv::set_volume` and `set_muted` SHALL fail with `Error::VolumeNotAvailable` and send nothing
when open MRP reports that the device cannot change the volume. Right after the MRP connect they
SHALL first wait for this report, with the time limit of the command list wait in
`playback-control`. Without open MRP this check SHALL NOT be made.

#### Scenario: HDMI audio without control
- **WHEN** MRP reports that volume control is not available
- **THEN** `set_volume(0.5)` fails with `Error::VolumeNotAvailable`

### Requirement: Mute
`set_muted(muted)` SHALL send an MRP `SetVolumeMutedMessage` with the output UID of the device. The
call SHALL NOT wait for an answer of the device, so `Ok` SHALL mean only that the message was
queued.

#### Scenario: Mute
- **WHEN** the caller calls `set_muted(true)`
- **THEN** the device gets `SetVolumeMutedMessage` with `is_muted` true

### Requirement: MRP volume calls on a closed or incomplete connection
`mrp::Client::set_volume` and `set_muted` SHALL fail with `Error::Closed` on a closed connection,
not with an error from the last value. Without an output UID from the device they SHALL fail with
`Error::Protocol`.

#### Scenario: Closed connection with no volume control
- **WHEN** the last value said that volume control is not available and the connection has closed
- **THEN** `set_volume` fails with `Error::Closed`

### Requirement: Volume is asked again after a UID change
What MRP asks at connect is in `mrp-connection`. When a device info message changes the output UID
to another UID, for example when the device joins or leaves a group, MRP SHALL ask the device again
for the volume, the mute state and the volume control capabilities of the new UID. Until the
answers arrive, the old values SHALL stay.

#### Scenario: Device joins a group
- **WHEN** a device info message changes the output UID to a cluster id
- **THEN** the volume, mute and capability queries are sent for the cluster id

### Requirement: Output devices of the group
`Volume::outputs` SHALL list the device itself first when it leads its group and is not a proxy
player, then the grouped devices of the device info. A UID listed twice SHALL appear once, with its
first entry. Known volumes of devices that stay in the group SHALL be kept. Output device updates
SHALL set their volume and mute state, from the cluster-aware list when it is not empty.

#### Scenario: UID listed twice
- **WHEN** the device info lists the same UID for two grouped devices
- **THEN** `outputs` has one entry for that UID, with the name of the first

### Requirement: Own output UID
`mrp::Client::own_output_uid` SHALL return the UID of the device in output device lists: its device
UID, else its unique identifier. This is the same value as the AirPlay TXT field `psi`. It SHALL
differ from the volume output UID when the device is in a group. The functions `output_device_uid`
and `own_output_uid` of `ratv-mrp` SHALL give these two UIDs from a device info message.

#### Scenario: Device in a group
- **WHEN** the device info has a device UID and a cluster id
- **THEN** `own_output_uid` returns the device UID

### Requirement: Change the output devices
`mrp::Client::add_outputs`, `remove_outputs` and `set_outputs` SHALL send a
`ModifyOutputContextRequestMessage` of type `SharedAudioPresentation` with the UIDs in both the
plain and the cluster-aware list. `set_output_volume(uid, volume)` SHALL fail with
`Error::InvalidArgument` for NaN, limit other values to 0.0 to 1.0, and send `SetVolumeMessage` for
that UID. `Ok` SHALL mean only that the message was queued.

#### Scenario: Add a speaker
- **WHEN** the caller calls `add_outputs(&["speaker"])`
- **THEN** the device gets a request that adds `speaker` in both lists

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

### Requirement: Volume state of the protocol crate
`VolumeState` of `ratv-mrp` SHALL track the volume from MRP messages with the rules of this
capability. `set_device` SHALL take the output UID and the output devices from a device info
message and return true when the output devices changed. `apply` SHALL update the state from a
message and return true when the volume changed. `output_device_uid` SHALL return the output UID
of the last device info.

#### Scenario: Volume change
- **WHEN** `apply` gets a volume change for the output UID with a new level
- **THEN** it returns true and `volume().level` has the new level

### Requirement: MRP volume messages of the protocol crate
The `ratv-mrp` builder `set_volume` SHALL limit the volume to 0.0 to 1.0, with -0.0 as 0.0, and
SHALL put NaN into the message as is, so a caller should check the value first. The replies to
`get_volume`, `get_volume_control_capabilities` and `get_volume_muted` have no UID, so `VolumeState`
SHALL take them as values of the connected device; a caller should ask only for that device.

#### Scenario: Volume above 1
- **WHEN** a caller builds `set_volume(1.5, uid)`
- **THEN** the message has the volume 1.0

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

### Requirement: Volume capability flags are typed
The capability flags in the MRP volume state SHALL be a flag set type with the constants
`RELATIVE` (1), `ABSOLUTE` (2), `ADJUSTMENT` (4) and `MUTE` (8), and a public raw value that keeps
every bit the device sent.

#### Scenario: Flags from the device
- **WHEN** the device reports capability flags 3
- **THEN** `capabilities` contains `RELATIVE` and `ABSOLUTE`, and its raw value is 3

### Requirement: No level without absolute volume control
When the last capability flags that the device sent for its output UID do not contain `ABSOLUTE`,
the level of the MRP volume state SHALL be `None`, and the volume of the entry of the device
itself in the output devices SHALL be `None`, also when the device reports a level. When the
device sent no capability flags, both SHALL follow the other rules of this capability.

#### Scenario: HDMI-CEC audio
- **WHEN** the device reports that volume control is available with capability flags 1, and a volume of 0.0
- **THEN** the level is `None`, `available` is `Some(true)` and `capabilities` has the raw value 1

#### Scenario: Own output entry
- **WHEN** the device leads its group, sent capability flags 1, and reports a volume of 0.0 for its own entry
- **THEN** the volume of that entry in the output devices is `None`, and the same report again is no change

#### Scenario: Absolute flag set
- **WHEN** the device reports capability flags 3 and a volume of 0.4
- **THEN** the level is `Some(0.4)`

### Requirement: MRP volume and mute messages ask for an answer
The MRP `SetVolumeMessage` of `set_volume` and `set_output_volume` and the `SetVolumeMutedMessage`
of `set_muted` SHALL carry a request identifier, as iOS sends them. The calls SHALL NOT wait for
the answer and SHALL NOT return an error of the answer. An answer of the device SHALL go to the
receivers of `messages()`.

#### Scenario: The device answers
- **WHEN** a caller calls `set_volume(0.4)` and the device answers the message
- **THEN** the call has already returned `Ok`, and a receiver of `messages()` gets the answer

#### Scenario: The device does not answer
- **WHEN** a caller calls `set_muted(true)` and the device sends no answer
- **THEN** the call returns `Ok` at once, and no later call fails because of it

#### Scenario: An error answer
- **WHEN** the device answers `set_output_volume` with an error code
- **THEN** the call has returned `Ok`, and the connection stays open
