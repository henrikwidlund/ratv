## ADDED Requirements

### Requirement: A device that refuses clients outside the home has its own AirPlay variant
`ratv_airplay::Error` SHALL have the variant `AccessDenied` for a device that refuses the client
because "Allow Access" in its AirPlay settings is "Only People Sharing This Home". The error text
SHALL say that the device allows access only to people who share its home.

#### Scenario: Error text
- **WHEN** a call fails with `Error::Airplay(AccessDenied)`
- **THEN** the error text names the access limit and holds no status number

### Requirement: is_access_denied tells that the Allow Access setting refused the client
`Error::is_access_denied` SHALL be true for `Error::Airplay(AccessDenied)`, and for a Companion
pairing step that failed with the device error code 58760. It SHALL be false for every other
error. For these errors `Error::is_auth` and `Error::is_transient` SHALL be false: pairing again
or a new try does not help until the setting is changed on the device.

#### Scenario: MRP connect
- **WHEN** an MRP connect fails with `Error::Airplay(AccessDenied)`
- **THEN** `is_access_denied` is true, and `is_auth` and `is_transient` are false

#### Scenario: Companion pairing start
- **WHEN** a Companion pairing step fails with the device error code 58760
- **THEN** `is_access_denied` is true, and `is_auth`, `is_transient` and `is_rejected` are false

#### Scenario: Other device error in pairing
- **WHEN** a Companion pairing step fails with the device error code 58822
- **THEN** `is_access_denied` is false

#### Scenario: Other status
- **WHEN** a call fails with `Error::Airplay(Status(403))`
- **THEN** `is_access_denied` is false

#### Scenario: Password errors
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordRequired)`
- **THEN** `is_access_denied` is false

### Requirement: is_rejected is true for the AirPlay access denied error
`Error::is_rejected` SHALL be true for `Error::Airplay(AccessDenied)`: the device got the request
and refused the client. This adds to the errors that the requirement "is_rejected tells that the
device answered with an error" names.

#### Scenario: Access denied
- **WHEN** an MRP connect fails with `Error::Airplay(AccessDenied)`
- **THEN** `is_rejected` is true

## MODIFIED Requirements

### Requirement: AirPlay errors name the failure
`ratv_airplay::Error` SHALL have one variant for each failure: `InvalidMessage` for a malformed
HTTP or RTSP message, `HeadTooLarge` for a message head over `http::MAX_HEAD_LEN`, `TooLarge` for
a body or data stream message size outside the allowed range, `Hap` for a decryption error,
`Plist` for a binary plist that is not valid, `Status` for an error status from the device, and
`MissingField` for a field that a response lacks.

#### Scenario: Error status
- **WHEN** the device answers pair-setup M3 with status 403
- **THEN** the error is `Status(403)`
