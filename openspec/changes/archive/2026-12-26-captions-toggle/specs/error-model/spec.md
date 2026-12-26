# Spec Delta

## ADDED Requirements

### Requirement: CaptionsUnknown tells that the caption state is not known
`Error::CaptionsUnknown` SHALL mean that the device did not say whether captions are on, so
`toggle_captions` sent nothing. `is_transient` SHALL be false for it. The variant SHALL exist
with every feature set, as `NoTextField` does.

#### Scenario: No caption state
- **WHEN** a call fails with `Error::CaptionsUnknown`
- **THEN** its message was not sent, `is_not_sent` is true and `is_transient` is false

## MODIFIED Requirements

### Requirement: is_not_sent tells that a request was not sent
`Error::is_not_sent` SHALL be true for `Closed`, `SendTimeout`, `QueueFull`, `NoEndpoints`,
`InvalidArgument`, `VolumeNotAvailable`, `NoChapter`, `NoTextField`, `CaptionsUnknown`,
`SiriActive`, `SiriDisabled`, `NotListed`, `NotConnected` and a Companion frame that is too
large. It SHALL be false for every other error, for example `Disconnected`, `NoAnswer` and
`Timeout`; false does not mean that the device got the request.

#### Scenario: Not sent in time
- **WHEN** a request fails with `Error::SendTimeout`
- **THEN** `is_not_sent` is true and it is safe to send the request again

#### Scenario: Connection closed while waiting
- **WHEN** a request fails with `Error::Disconnected`
- **THEN** `is_not_sent` is false

#### Scenario: Caption state not known
- **WHEN** `toggle_captions` fails with `Error::CaptionsUnknown`
- **THEN** `is_not_sent` is true
