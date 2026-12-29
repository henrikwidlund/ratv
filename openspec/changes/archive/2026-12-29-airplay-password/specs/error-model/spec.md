## ADDED Requirements

### Requirement: AirPlay password errors have their own variants
`ratv_airplay::Error` SHALL have the variant `PasswordRequired` for a password challenge during
connect when no password is set, and the variant `PasswordRejected` for a status 401 during
connect after an answer with the password. Neither SHALL be reported as `Status(401)`.

#### Scenario: Password challenge without a password
- **WHEN** the device answers the first SETUP with a password challenge and no password is set
- **THEN** the error is `PasswordRequired`

#### Scenario: Password not accepted
- **WHEN** the device answers a request of the connect that carried the password answer with status 401
- **THEN** the error is `PasswordRejected`

### Requirement: Helpers tell the AirPlay password errors apart
`Error::is_password_required` SHALL be true only for `Error::Airplay(PasswordRequired)`, and
`Error::is_password_rejected` only for `Error::Airplay(PasswordRejected)`. Both SHALL exist only
with the feature `mrp`. `Error::is_auth` and `Error::is_transient` SHALL be false for both
errors: pairing again or trying again does not help; the caller sets or corrects
`ClientOptions::airplay_password`.

#### Scenario: Password required
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordRequired)`
- **THEN** `is_password_required` is true, and `is_password_rejected`, `is_auth` and `is_transient` are false

#### Scenario: Other status
- **WHEN** an MRP connect fails with `Error::Airplay(Status(401))`
- **THEN** `is_password_required` and `is_password_rejected` are false

## MODIFIED Requirements

### Requirement: is_rejected tells that the device answered with an error
`Error::is_rejected` SHALL be true for a Companion device error answer, an MRP device error, an
MRP command that failed (`Error::CommandFailed`), and an AirPlay error status or password
error. So Companion connect gives it when the device rejects the system info or session start
request, and MRP connect and pairing give it when the device answers an RTSP request with an
error status. It SHALL be false for every other error, also other pairing errors. It SHALL NOT
look through pairing steps.

#### Scenario: App without a handler
- **WHEN** an MRP command fails with handler status 404
- **THEN** `is_rejected` is true

#### Scenario: Password required
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordRequired)`
- **THEN** `is_rejected` is true
