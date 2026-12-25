# Spec Delta

## MODIFIED Requirements

### Requirement: Mute
`set_muted(muted)` SHALL send an MRP `SetVolumeMutedMessage` with the output UID of the device. The
call SHALL NOT wait for an answer of the device, so `Ok` SHALL mean only that the message was
queued.

#### Scenario: Mute
- **WHEN** the caller calls `set_muted(true)`
- **THEN** the device gets `SetVolumeMutedMessage` with `is_muted` true

## ADDED Requirements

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
