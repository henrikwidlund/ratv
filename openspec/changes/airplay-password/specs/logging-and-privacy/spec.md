## ADDED Requirements

### Requirement: The AirPlay password is never logged
The AirPlay password, the hash made from it and the value of the `Authorization` header SHALL NOT
be in any log line, also with the feature `sensitive-logs`. `Debug` of `ClientOptions` and of the
RTSP session state SHALL NOT show the password, the hash or the header value. The library SHALL
log one `debug` line `password challenge`, with no values, for each password challenge, also
when no password is set.

#### Scenario: Connect with sensitive logs
- **WHEN** a caller connects with a password, `sensitive-logs` on and trace logs on
- **THEN** no log line holds the password, the hash or the `Authorization` value, and one line says `password challenge`

#### Scenario: Debug of the options
- **WHEN** a caller formats `ClientOptions` with a password set with `{:?}`
- **THEN** the text does not hold the password

#### Scenario: Challenge without a password
- **WHEN** the device asks for a password, no password is set and debug logs are on
- **THEN** one line says `password challenge`
