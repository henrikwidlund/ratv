## ADDED Requirements

### Requirement: The dns fuzz target checks the pairing disabled flag
The `dns` fuzz target SHALL build a response for one device with an AirPlay service and a
Companion service, each with or without its value (`acl`, `rpFl`) as the input picks, and SHALL
check that `Device::pairing_disabled` gives the result that these two values stand for.

#### Scenario: Built values of the home setting
- **WHEN** the `dns` target builds a response with AirPlay `acl` `1` and Companion `rpFl` `0x367a6`
- **THEN** it checks that `Device::pairing_disabled` gives true

#### Scenario: Built response with neither value
- **WHEN** the `dns` target builds a response with no `acl` entry and no `rpFl` entry
- **THEN** it checks that `Device::pairing_disabled` gives no value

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

#### Scenario: Companion rpFl value
- **WHEN** the `dns` target finds a device with a Companion `rpFl` TXT value
- **THEN** it calls `Device::pairing_disabled`, which parses that value
