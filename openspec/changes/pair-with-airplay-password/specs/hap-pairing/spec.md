## ADDED Requirements

### Requirement: Pairing can finish with the AirPlay password
`PinPrompt::finish_with_password` SHALL complete pair-setup with the given AirPlay password as the
secret, over Companion and over AirPlay. It SHALL send the same messages as `PinPrompt::finish`
and give the same credentials. Every password that is not empty SHALL be used as it is, also one
of digits only. It is for a device that requires an AirPlay password: such a device shows no PIN.

#### Scenario: Companion pairing with the password
- **WHEN** the device expects the password `hunter2-airplay` and `finish_with_password` is called with it over Companion
- **THEN** pair-setup M3 and M5 are sent and the call returns the credentials

#### Scenario: AirPlay pairing with the password
- **WHEN** the device expects the password `hunter2-airplay` and `finish_with_password` is called with it over AirPlay
- **THEN** the call returns the credentials, and each pair-setup request carries the pairing name

#### Scenario: Pairing picked from the endpoints
- **WHEN** `ratv::pair` picked AirPlay and `finish_with_password` is called with the right password
- **THEN** the call returns the credentials

#### Scenario: Wrong password
- **WHEN** `finish_with_password` is called with a password that the device does not expect
- **THEN** it fails with `Error::Hap` holding the device error, as a wrong PIN does

### Requirement: An empty pairing password is refused
`PinPrompt::finish_with_password` SHALL fail with `Error::InvalidArgument(Argument::Password)`
and send nothing when the password is empty. The prompt SHALL be used up then, so pairing must
start again.

#### Scenario: Empty password over Companion
- **WHEN** `finish_with_password` is called with an empty password over Companion
- **THEN** it fails with `Error::InvalidArgument(Argument::Password)` and pair-setup M3 is not sent

#### Scenario: Empty password over AirPlay
- **WHEN** `finish_with_password` is called with an empty password over AirPlay
- **THEN** it fails with `Error::InvalidArgument(Argument::Password)` and no request follows pair-setup M1
