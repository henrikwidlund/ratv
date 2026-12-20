# Spec Delta

## ADDED Requirements

### Requirement: Protocol can get new protocols
`Protocol` SHALL name the protocols of a handle, `Companion` and `Mrp`. It SHALL be
`#[non_exhaustive]`, so a new protocol is not a breaking change, and a `match` on `Protocol`
outside the crate needs a wildcard arm.

#### Scenario: Match without a wildcard arm
- **WHEN** code outside the crate matches `Protocol` with arms for `Companion` and `Mrp` only
- **THEN** the code does not compile
