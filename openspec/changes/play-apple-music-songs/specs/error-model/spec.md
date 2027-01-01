# Spec Delta

## MODIFIED Requirements

### Requirement: Argument names the value that is not valid
`Error::InvalidArgument` SHALL name the argument with one `Argument` value: `Volume`, `Position`,
`Seconds`, `Rate`, `Rating`, `PacketSize`, `Timeout`, `ConnectTimeout`, `StallTimeout`,
`WriteTimeout`, `Name`, `MacAddress`, `Pin`, `Password`, `MessageSize`, `Songs` or `StartIndex`.
The error text SHALL be `invalid ` followed by `Argument::as_str`, which is lowercase except for
`MAC` and `PIN`. `Argument` SHALL be `#[non_exhaustive]`.

#### Scenario: Packet size text
- **WHEN** a Siri packet is too large
- **THEN** the error is `Error::InvalidArgument(Argument::PacketSize)` with the text `invalid packet size`

#### Scenario: PIN text
- **WHEN** a PIN has a letter
- **THEN** the error text is `invalid PIN`

#### Scenario: Password text
- **WHEN** a pairing password is empty
- **THEN** the error text is `invalid password`

#### Scenario: Songs text
- **WHEN** a song list is empty
- **THEN** the error text is `invalid songs`

#### Scenario: Start index text
- **WHEN** a start index is not in the song list
- **THEN** the error text is `invalid start index`
