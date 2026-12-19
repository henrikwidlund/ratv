# Spec Delta

## MODIFIED Requirements

### Requirement: InvalidArgument covers every value that is not valid
`Error::InvalidArgument` SHALL mean that a value is outside its range, an option of a connect or
pairing call is not valid, a PIN is not only digits, text is not a MAC address, or an MRP message
is over 4 MiB.

#### Scenario: Value that is not valid
- **WHEN** a call fails with `Error::InvalidArgument`
- **THEN** nothing was sent and `is_transient` is false

### Requirement: Argument names the value that is not valid
`Error::InvalidArgument` SHALL name the argument with one `Argument` value: `Volume`, `Position`,
`Seconds`, `Rate`, `Rating`, `PacketSize`, `Timeout`, `ConnectTimeout`, `StallTimeout`,
`WriteTimeout`, `Name`, `MacAddress`, `Pin` or `MessageSize`. The error text SHALL be `invalid `
followed by `Argument::as_str`, which is lowercase except for `MAC` and `PIN`. `Argument` SHALL be
`#[non_exhaustive]`.

#### Scenario: Packet size text
- **WHEN** a Siri packet is too large
- **THEN** the error is `Error::InvalidArgument(Argument::PacketSize)` with the text `invalid packet size`

#### Scenario: PIN text
- **WHEN** a PIN has a letter
- **THEN** the error text is `invalid PIN`

### Requirement: is_too_large tells that a Companion message was too large
`Error::is_too_large` SHALL be true for a Companion frame that is larger than the frame
limit. From a call on an open connection it is our message, for example a very long text or URL;
`companion-connection` says what is sent then. From `closed` and from Companion connect after pair
verify it is a frame from the device. From Companion pairing it is a name, model or client id that
is too long, and the pairing ends.

#### Scenario: Very long text
- **WHEN** `set_text` is called with text that makes the frame too large
- **THEN** the call fails with an error where `is_too_large` and `is_not_sent` are true

## ADDED Requirements

### Requirement: is_too_large tells that an MRP message was too large
`Error::is_too_large` SHALL also be true for `Error::InvalidArgument(Argument::MessageSize)`: an
MRP message from a caller that is larger than 4 MiB after encoding.

#### Scenario: Very large MRP message
- **WHEN** `mrp::Client::send` is called with a message over 4 MiB after encoding
- **THEN** the call fails with an error where `is_too_large` and `is_not_sent` are true

### Requirement: TaskPanicked names a panic of the background task
`Error::TaskPanicked` SHALL be the reason from `closed` when the background task of a connection
panicked. It is a bug in the library. `is_transient` and `is_not_sent` SHALL be false for it.

#### Scenario: Reason after a panic
- **WHEN** the background task panics
- **THEN** `closed` returns `Error::TaskPanicked`, and `is_transient` is false
