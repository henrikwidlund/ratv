## ADDED Requirements

### Requirement: An empty AirPlay password is refused
A connect SHALL fail with `Error::InvalidArgument(Argument::Password)` before it opens a
connection or sends anything when `ClientOptions::airplay_password` is set to an empty text.
This SHALL hold for every connect call, also for one that connects only Companion. A text that
is not empty SHALL be accepted as it is.

#### Scenario: An empty password
- **WHEN** `connect` is called with `airplay_password` set to an empty text
- **THEN** it fails with `Error::InvalidArgument(Argument::Password)` and the device receives nothing

#### Scenario: A password of one blank
- **WHEN** `connect` is called with `airplay_password` set to one blank
- **THEN** the connect does not fail with `Error::InvalidArgument`
