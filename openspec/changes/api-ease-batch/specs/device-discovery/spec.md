# Spec Delta

## ADDED Requirements

### Requirement: A scan with no service types returns at once
With an empty `ScanOptions::services`, the scan SHALL return an empty list at once, without binding
a socket and without sending a query.

#### Scenario: No service types
- **WHEN** `ScanOptions::services` is empty and the timeout is 5 s
- **THEN** the scan returns an empty list at once and binds no socket
