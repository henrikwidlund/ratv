## MODIFIED Requirements

### Requirement: InvalidArgument covers every value that is not valid
`Error::InvalidArgument` SHALL mean that a value is outside its range, an option of a connect or
pairing call is not valid, a PIN is not only digits, a pairing password or the AirPlay password
of the connect options is empty, text is not a MAC address, or an MRP message is over 4 MiB.

#### Scenario: Value that is not valid
- **WHEN** a call fails with `Error::InvalidArgument`
- **THEN** nothing was sent and `is_transient` is false
