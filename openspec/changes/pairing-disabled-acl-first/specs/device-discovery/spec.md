## MODIFIED Requirements

### Requirement: Pairing disabled flag
`pairing_disabled` SHALL read two values. AirPlay `acl`: `1` is true, `0` is false, another
text is no value. Companion `rpFl`: one hex number of at most 64 bits, with or without `0x` or
`0X` before it; bit `0x04` set is true, clear is false, another text is no value. The result
SHALL be the AirPlay value when it is true or false, else the Companion value. It SHALL NOT read
another TXT value or another service.

#### Scenario: Access for everyone
- **WHEN** AirPlay `acl` is `0` and Companion `rpFl` is `0x367A2`
- **THEN** `pairing_disabled` gives false

#### Scenario: Access for the same network
- **WHEN** AirPlay `acl` is `0` and Companion `rpFl` is `0x36782`
- **THEN** `pairing_disabled` gives false

#### Scenario: Access only for the home
- **WHEN** AirPlay `acl` is `1` and Companion `rpFl` is `0x367A6`
- **THEN** `pairing_disabled` gives true

#### Scenario: Only the AirPlay value is known
- **WHEN** the device has no Companion service and AirPlay `acl` is `1`
- **THEN** `pairing_disabled` gives true

#### Scenario: Only the Companion value is known
- **WHEN** the device has no AirPlay service and Companion `rpFl` is `0x36782`
- **THEN** `pairing_disabled` gives false

#### Scenario: The two values do not agree
- **WHEN** AirPlay `acl` is `0` and Companion `rpFl` is `0x367A6`
- **THEN** `pairing_disabled` gives false

#### Scenario: The two values do not agree the other way
- **WHEN** AirPlay `acl` is `1` and Companion `rpFl` is `0x36782`
- **THEN** `pairing_disabled` gives true

#### Scenario: The AirPlay value has an unknown form
- **WHEN** AirPlay `acl` is `2` and Companion `rpFl` is `0x367A6`
- **THEN** `pairing_disabled` gives true

#### Scenario: No value can be read
- **WHEN** AirPlay `acl` is `2` and the Companion service has no `rpFl` value
- **THEN** `pairing_disabled` gives no value

#### Scenario: A value of another service
- **WHEN** the device has only a RAOP service, with `acl` `1` and `rpFl` `0x367A6`
- **THEN** `pairing_disabled` gives no value
