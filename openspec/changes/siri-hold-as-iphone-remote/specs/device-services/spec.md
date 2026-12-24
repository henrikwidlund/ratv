# Spec Delta

## MODIFIED Requirements

### Requirement: Siri setting
`siri_enabled` SHALL be read at connect from the answer to `FetchSiriStatus` when that answer
holds Siri information that can be read, else from the system info answer. It SHALL be updated
with each `SiriStatus` event, which the device also sends when the user account changed; an event
that comes before the connect answers has priority over them. It SHALL be `None` when the device
does not say.

#### Scenario: Siri turned off
- **WHEN** the device sends a `SiriStatus` event that says Siri is off
- **THEN** `siri_enabled` returns `Some(false)`

#### Scenario: The fetch and the system info differ
- **WHEN** the system info answer says Siri is on and the `FetchSiriStatus` answer says Siri is off
- **THEN** `siri_enabled` returns `Some(false)`

#### Scenario: The fetch is refused
- **WHEN** the device answers `FetchSiriStatus` with an error and the system info answer says Siri is on
- **THEN** `siri_enabled` returns `Some(true)`
