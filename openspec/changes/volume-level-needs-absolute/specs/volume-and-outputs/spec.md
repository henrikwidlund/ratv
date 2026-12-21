# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

### Requirement: Volume state of the protocol crate
`VolumeState` of `ratv-mrp` SHALL track the volume from MRP messages with the rules of this
capability. `set_device` SHALL take the output UID and the output devices from a device info
message and return true when the output devices changed. `apply` SHALL update the state from a
message and return true when the volume changed. `output_device_uid` SHALL return the output UID
of the last device info.

#### Scenario: Volume change
- **WHEN** `apply` gets a volume change for the output UID with a new level
- **THEN** it returns true and `volume().level` has the new level
