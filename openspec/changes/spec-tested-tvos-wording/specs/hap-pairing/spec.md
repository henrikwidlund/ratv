## MODIFIED Requirements

### Requirement: Pairing picks the protocol from the endpoints
`pair` SHALL use Companion when the endpoints have a Companion address, else AirPlay. With neither
address it SHALL fail with `Error::NoEndpoints`. Credentials from Companion pairing SHALL be
usable for Companion and for MRP connections on the tested tvOS versions. `ratv::companion::pair`
and `ratv::mrp::pair` pair over one protocol, with the same input checks.
`build-features-and-platforms` gives the features that each of these needs.

#### Scenario: Both addresses
- **WHEN** `pair` gets endpoints with a Companion and an AirPlay address
- **THEN** it pairs over Companion

#### Scenario: AirPlay only
- **WHEN** `pair` gets endpoints with only an AirPlay address
- **THEN** it pairs over AirPlay

#### Scenario: No address
- **WHEN** `pair` gets endpoints with no address
- **THEN** it fails with `Error::NoEndpoints`
