# Spec Delta

## MODIFIED Requirements

### Requirement: Messages can be sent without a wait
`mrp::Client::send` SHALL queue any `Payload` without an identifier. `Ok` SHALL only mean that the
message was queued. It SHALL fail with `Error::Closed`, `Error::QueueFull` or, for a message over
4 MiB, `Error::InvalidArgument`, and then nothing is sent. The `mrp` module SHALL re-export
`Payload`, `proto` and `Envelope`, so own messages need only the `ratv` crate.

#### Scenario: An own message
- **WHEN** a caller calls `send` with a message from `proto` on a connected client
- **THEN** the call returns `Ok` and the device receives the message without an identifier

## ADDED Requirements

### Requirement: MRP messages over 4 MiB are refused
`mrp::Client::send` and `mrp::Client::request` SHALL refuse a message that is larger than 4 MiB
after encoding, with `Error::InvalidArgument(Argument::MessageSize)`. The message SHALL NOT be
written to the outbox, no answer SHALL be waited for, and the connection SHALL stay open. The
background task SHALL NOT panic because of the size of a message from a caller.

#### Scenario: A message that is too large
- **WHEN** a caller sends an MRP message that is 4 MiB plus a few bytes after encoding
- **THEN** the call fails with `Error::InvalidArgument(Argument::MessageSize)`, `is_too_large` and `is_not_sent` are true, and the next request gets its answer

### Requirement: try_encode writes a message only up to a size
`ratv_mrp::try_encode` SHALL write nothing and return the length of the message with its length
prefix when that length is over `max`. Otherwise it SHALL write the same bytes as
`ratv_mrp::encode`.

#### Scenario: One byte over the limit
- **WHEN** `try_encode` is called with `max` one byte below the length of the message with its prefix
- **THEN** it returns that length and the buffer is unchanged

#### Scenario: At the limit
- **WHEN** `try_encode` is called with `max` equal to that length
- **THEN** it writes the same bytes as `encode`
