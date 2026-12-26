# Spec Delta

## ADDED Requirements

### Requirement: app_details uses Companion only
`AppleTv::app_details` SHALL use Companion only. On a handle without a Companion client it
SHALL fail with `Error::NotConnected(Protocol::Companion)` and SHALL send nothing.

#### Scenario: A handle with MRP only
- **WHEN** a handle has only MRP and `app_details(0)` is called
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)`, and the device gets no message for it
