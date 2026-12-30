## ADDED Requirements

### Requirement: A locked password check fails the connect
When the device answers a request of the connect that carried an `Authorization` header with
status 453, the connect SHALL fail with `Error::Airplay(PasswordLocked)`. The library SHALL send
TEARDOWN and close the connections as for every failed step after pair-verify, and SHALL NOT
send the request again.

#### Scenario: Second SETUP gets status 453
- **WHEN** the device asks for a password, the option holds a password and the device answers the second SETUP with status 453
- **THEN** `connect` fails with `Error::Airplay(PasswordLocked)`, no third SETUP is sent, and TEARDOWN is sent

#### Scenario: RECORD gets status 453 after the answer
- **WHEN** the device accepts the second SETUP and answers RECORD with status 453
- **THEN** `connect` fails with `Error::Airplay(PasswordLocked)` and TEARDOWN is sent

#### Scenario: Status 453 with no challenge
- **WHEN** the device sends no password challenge and answers RECORD with status 453
- **THEN** `connect` fails with `Error::Airplay(Status(453))`

#### Scenario: AppleTv with Companion
- **WHEN** `AppleTv::connect` runs with both protocols and the MRP connect fails with `Error::Airplay(PasswordLocked)`
- **THEN** the handle is connected with Companion only, and `connect_error` for MRP gives `Error::Airplay(PasswordLocked)`
