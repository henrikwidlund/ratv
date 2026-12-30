## ADDED Requirements

### Requirement: The pairing password is never logged
The password given to `PinPrompt::finish_with_password` SHALL NOT be in any log line, also with
the feature `sensitive-logs`.

#### Scenario: Pairing with the password and sensitive logs
- **WHEN** a caller pairs with `finish_with_password`, `sensitive-logs` on and trace logs on
- **THEN** no log line holds the password
