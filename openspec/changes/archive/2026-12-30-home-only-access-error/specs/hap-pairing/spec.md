## ADDED Requirements

### Requirement: A Companion pairing reply with a device error
For a reply that is an OPACK dictionary without `_pd` data but with `_ec` or `_em`,
`ratv_companion::pairing::decode` SHALL fail with the device error: the code from `_ec` (0 when
missing or not an integer), the domain from `_ed` and the message from `_em` (empty when missing). In pairing, this
error SHALL be the source of the pairing step error as it is, with no pairing reply error around
it.

#### Scenario: Reply of a device that allows only its home
- **WHEN** the device answers pair-setup M1 with a dictionary of `_ec` 58760 and `_em` `Non-home access not allowed`
- **THEN** `pair` fails with a pairing step error for `pair-setup M2` whose source is the Companion device error with code 58760, an empty domain and that message

#### Scenario: Only a message
- **WHEN** a pairing reply is a dictionary with `_em` and no `_ec` and no `_pd`
- **THEN** `decode` fails with the device error with code 0 and that message

#### Scenario: Pairing data and an error code
- **WHEN** a pairing reply is a dictionary with `_pd` data and `_ec`
- **THEN** `decode` returns the pairing data

### Requirement: The AirPlay pairing start is refused with status 403
When the device answers a request of the AirPlay pairing start (`POST /pair-pin-start` or
pair-setup M1) with status 403, `ratv::mrp::pair` SHALL fail with `Error::Airplay(AccessDenied)`.
Every other error status SHALL stay `Status`. A status 403 for a later pairing step SHALL stay
`Status(403)`.

#### Scenario: Status 403 at the start
- **WHEN** the device answers the pairing start with status 403
- **THEN** `pair` fails with `Error::Airplay(AccessDenied)` and no pair-setup M3 is sent

#### Scenario: Other status at the start
- **WHEN** the device answers the pairing start with status 500
- **THEN** `pair` fails with `Error::Airplay(Status(500))`

#### Scenario: Status 403 after the PIN
- **WHEN** the device answers pair-setup M3 with status 403
- **THEN** the call fails with `Error::Airplay(Status(403))`

#### Scenario: Pairing through the handle function
- **WHEN** `ratv::pair` picks AirPlay and the device answers the pairing start with status 403
- **THEN** the call fails with an error for which `is_access_denied` is true

## MODIFIED Requirements

### Requirement: Companion pairing skips frames of other types
While a Companion pairing step waits for its reply, it SHALL skip frames that are not pairing
replies, such as the NO_OP frames that the device sends to a client on another subnet, and SHALL
use the first pairing reply. A reply that is not a valid pairing payload SHALL fail the step with
`Error::PairingStep` whose cause is the pairing reply error (see `error-model`), or the device
error for a reply that holds one.

#### Scenario: NO_OP before the reply
- **WHEN** the device sends a NO_OP frame and then the pair-setup M2 reply
- **THEN** pairing reads M2 and returns the PIN prompt

### Requirement: A Companion pairing reply without pairing data
For a reply that is valid OPACK but not a dictionary with `_pd` data, and that has no `_ec` and no
`_em`, `ratv_companion::pairing::decode` SHALL fail with an invalid field error for `_pd`. In
pairing, this error SHALL be the source of the pairing reply error.

#### Scenario: Reply without `_pd`
- **WHEN** the device answers a pairing message with an OPACK dictionary that has no `_pd`, no `_ec` and no `_em`
- **THEN** `decode` fails with an invalid field error for `_pd`
