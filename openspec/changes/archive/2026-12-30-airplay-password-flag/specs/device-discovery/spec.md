## ADDED Requirements

### Requirement: AirPlay password flag
`airplay_password_required` SHALL read AirPlay `flags` as one hex number, with or without `0x`
or `0X` before it. It SHALL be true when bit `0x80` of the number is set and false when it is not. It
SHALL give no value when the device has no AirPlay service, when that service has no `flags`
value, and when the value is not a hex number that fits in 64 bits. It SHALL NOT read another
TXT value or another service.

#### Scenario: Password setting off
- **WHEN** AirPlay `flags` is `0x18644`
- **THEN** `airplay_password_required` gives false

#### Scenario: Password setting on
- **WHEN** AirPlay `flags` is `0x184c4`
- **THEN** `airplay_password_required` gives true

#### Scenario: No flags value
- **WHEN** the AirPlay service has no `flags` value
- **THEN** `airplay_password_required` gives no value

#### Scenario: Flags value that is not hex
- **WHEN** AirPlay `flags` is `0x8z`
- **THEN** `airplay_password_required` gives no value

#### Scenario: Only RAOP has the bit
- **WHEN** the device has no AirPlay service and RAOP `sf` is `0x184c4`
- **THEN** `airplay_password_required` gives no value
