## ADDED Requirements

### Requirement: The dns fuzz target checks the AirPlay password flag
The `dns` fuzz target SHALL build a response for one device with an AirPlay `flags` value from a
number of the input, and SHALL check that `Device::airplay_password_required` gives bit `0x80`
of that number.

#### Scenario: Built AirPlay flags value
- **WHEN** the `dns` target builds a response with the AirPlay `flags` value `0x184c4`
- **THEN** it checks that `Device::airplay_password_required` gives true

## MODIFIED Requirements

### Requirement: The dns fuzz target reads every TXT value
The `dns` fuzz target SHALL call each `Device` method that reads a TXT value of a found device,
so the parsers of these values are fuzzed too.

#### Scenario: AirPlay features value
- **WHEN** the `dns` target finds a device with an AirPlay `features` TXT value
- **THEN** it calls `Device::airplay_features`, which parses that value

#### Scenario: AirPlay flags value
- **WHEN** the `dns` target finds a device with an AirPlay `flags` TXT value
- **THEN** it calls `Device::airplay_password_required`, which parses that value
