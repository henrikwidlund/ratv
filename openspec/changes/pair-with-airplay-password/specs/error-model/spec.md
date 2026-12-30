## ADDED Requirements

### Requirement: A locked AirPlay password check has its own variant
`ratv_airplay::Error` SHALL have the variant `PasswordLocked` for a status 453 during connect
after an answer with the password. It SHALL NOT be reported as `Status(453)`. A status 453 for a
request without the password answer SHALL stay `Status(453)`.

#### Scenario: Status 453 after the answer
- **WHEN** the device answers a request of the connect that carried the password answer with status 453
- **THEN** the error is `PasswordLocked`

#### Scenario: Status 453 without an answer
- **WHEN** the device sent no password challenge and answers RECORD with status 453
- **THEN** the error is `Status(453)`

### Requirement: A helper tells the locked AirPlay password check
`Error::is_password_locked` SHALL be true only for `Error::Airplay(PasswordLocked)`, and SHALL
exist only with the feature `mrp`. For this error `Error::is_rejected` SHALL be true, and
`Error::is_password_required`, `Error::is_password_rejected`, `Error::is_auth` and
`Error::is_transient` SHALL be false: the time of the lock is not known, and pairing again does
not help.

#### Scenario: Locked
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordLocked)`
- **THEN** `is_password_locked` and `is_rejected` are true, and `is_password_required`, `is_password_rejected`, `is_auth` and `is_transient` are false

#### Scenario: Other status
- **WHEN** an MRP connect fails with `Error::Airplay(Status(453))`
- **THEN** `is_password_locked` is false

#### Scenario: Wrong password
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordRejected)`
- **THEN** `is_password_locked` is false

## MODIFIED Requirements

### Requirement: InvalidArgument covers every value that is not valid
`Error::InvalidArgument` SHALL mean that a value is outside its range, an option of a connect or
pairing call is not valid, a PIN is not only digits, a pairing password is empty, text is not a
MAC address, or an MRP message is over 4 MiB.

#### Scenario: Value that is not valid
- **WHEN** a call fails with `Error::InvalidArgument`
- **THEN** nothing was sent and `is_transient` is false

### Requirement: Argument names the value that is not valid
`Error::InvalidArgument` SHALL name the argument with one `Argument` value: `Volume`, `Position`,
`Seconds`, `Rate`, `Rating`, `PacketSize`, `Timeout`, `ConnectTimeout`, `StallTimeout`,
`WriteTimeout`, `Name`, `MacAddress`, `Pin`, `Password` or `MessageSize`. The error text SHALL be
`invalid ` followed by `Argument::as_str`, which is lowercase except for `MAC` and `PIN`.
`Argument` SHALL be `#[non_exhaustive]`.

#### Scenario: Packet size text
- **WHEN** a Siri packet is too large
- **THEN** the error is `Error::InvalidArgument(Argument::PacketSize)` with the text `invalid packet size`

#### Scenario: PIN text
- **WHEN** a PIN has a letter
- **THEN** the error text is `invalid PIN`

#### Scenario: Password text
- **WHEN** a pairing password is empty
- **THEN** the error text is `invalid password`
