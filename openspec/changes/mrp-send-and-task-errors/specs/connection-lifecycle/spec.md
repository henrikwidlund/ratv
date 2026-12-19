# Spec Delta

## MODIFIED Requirements

### Requirement: Closed returns the reason of the close
`closed` SHALL wait until the connection closes and return the error that closed it, or `None`
after `close` or a drop. It SHALL return at once when the connection is already closed. After
`close`, it can still return a write error or `Error::NoAnswer` when the device did not read, or
`Error::Disconnected` when the device closed first. A task that panics SHALL also close, and
`closed` then returns `Error::TaskPanicked`.

#### Scenario: The device closes the connection
- **WHEN** the device closes the Companion connection
- **THEN** `closed` returns `Error::Disconnected`

#### Scenario: The background task panics
- **WHEN** the background task of a connection panics
- **THEN** the connection closes, and `closed` returns `Error::TaskPanicked`
