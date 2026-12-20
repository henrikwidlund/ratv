# Spec Delta

## ADDED Requirements

### Requirement: Advisory and duplicate rules of cargo deny
`cargo deny` SHALL fail for a dependency with a vulnerability, unmaintained or unsound advisory,
unless `deny.toml` ignores that advisory by its id. A crate in more than one version SHALL give
only a warning. Wildcard version requirements SHALL be allowed. Crates with `publish = false`
SHALL NOT need a license from the allow list.

#### Scenario: Advisory
- **WHEN** a dependency in `Cargo.lock` gets a vulnerability advisory
- **THEN** `cargo deny check` fails

#### Scenario: Two versions of one crate
- **WHEN** two dependencies need different major versions of the same crate
- **THEN** `cargo deny check` warns and passes
