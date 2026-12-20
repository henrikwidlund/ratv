# Spec Delta

## ADDED Requirements

### Requirement: Data stream sequence numbers start at a random number
For each connection, the first `sync` message that the library sends on the data stream SHALL have
a random sequence number. Each further `sync` message SHALL have the number of the one before plus
one. `DataStream::new` SHALL use the first number that it is given.

#### Scenario: The first sync messages
- **WHEN** a data stream made with the first number 4294967301 sends two `sync` messages
- **THEN** they have the sequence numbers 4294967301 and 4294967302
