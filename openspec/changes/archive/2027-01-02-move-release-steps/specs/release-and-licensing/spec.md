## MODIFIED Requirements

### Requirement: Publish with trusted publishing
The publish job SHALL get its crates.io token from trusted publishing in the GitHub environment
`release`, and SHALL publish the crates in dependency order with `--locked`. Trusted publishing
works only for a crate that is already on crates.io. So the first version of each crate is
published by hand, outside the workflow, as `docs/release.md` ("Setup for the first release")
describes.

#### Scenario: Normal release
- **WHEN** all checks of a tag run pass and no crate of that version is on crates.io
- **THEN** the publish job gets a short-lived token and publishes all seven crates

#### Scenario: First release
- **WHEN** the maintainer has published the first version of each crate by hand and pushes its tag
- **THEN** the publish job requests no token and publishes nothing, and the GitHub release is made
