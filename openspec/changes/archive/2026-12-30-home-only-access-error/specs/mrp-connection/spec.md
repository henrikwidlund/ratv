## ADDED Requirements

### Requirement: An empty pair-verify answer fails the connect
When the device answers pair-verify M1 with status 200 and an empty body, the connect SHALL fail
with `Error::Airplay(AccessDenied)`. The library SHALL send no pair-verify M3 and SHALL close the
connection as for every failed pair-verify. An answer with a body SHALL be handled as pair-verify
M2.

#### Scenario: Empty answer
- **WHEN** the device answers pair-verify M1 with status 200 and no body
- **THEN** `connect` fails with `Error::Airplay(AccessDenied)`, and no pair-verify M3 and no SETUP are sent

#### Scenario: Answer with a body that has no state
- **WHEN** the device answers pair-verify M1 with status 200 and a body that is not a pair-verify M2
- **THEN** `connect` fails with the pairing error of that body, not with `AccessDenied`

#### Scenario: Error status
- **WHEN** the device answers pair-verify M1 with status 403 and no body
- **THEN** `connect` fails with `Error::Airplay(Status(403))`

#### Scenario: AppleTv with Companion
- **WHEN** `AppleTv::connect` runs with both protocols and the MRP connect fails with `Error::Airplay(AccessDenied)`
- **THEN** the handle is connected with Companion only, and `connect_error` for MRP gives `Error::Airplay(AccessDenied)`
