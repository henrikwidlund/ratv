# Spec Delta

## MODIFIED Requirements

### Requirement: Debug of the connection buffers shows lengths only
`Debug` of the Companion connection state, the AirPlay channel, the AirPlay data stream and the
outbox of the Companion and MRP clients SHALL show only buffer lengths, flags, counters and
limits, because their buffers can hold plain text and audio. So `Debug` of `companion::Client`,
`mrp::Client` and `AppleTv` SHALL show no message bytes. `Debug` of a `ButtonHold` SHALL show the
button, not the client. This holds with and without the feature `sensitive-logs`.

#### Scenario: Debug of a connection with buffered data
- **WHEN** a caller formats the Companion connection state with `{:?}` while its buffers hold a message
- **THEN** the output shows the buffer lengths and not the message bytes

#### Scenario: Debug of a client with queued text
- **WHEN** a caller formats an `AppleTv` with `{:?}` while text input waits in the outbox
- **THEN** the output shows the outbox length and not the text

## ADDED Requirements

### Requirement: Debug of account data and text input shows lengths only
`Debug` of `ratv_companion::Account` SHALL show the lengths of its id and name, and `Debug` of
`ratv_companion::text_input::TextSession` SHALL show the lengths of its UUID and text, not their
content, also with the feature `sensitive-logs`.

#### Scenario: Debug of an account
- **WHEN** a caller formats an `Account` with id `id-123` and name `Jane Doe` with `{:?}`
- **THEN** the output is `Account { id_len: 6, name_len: 8 }`

#### Scenario: Debug of a text session
- **WHEN** a caller formats a `TextSession` with a 16-byte UUID and the text `typed secret` with `{:?}`
- **THEN** the output is `TextSession { uuid_len: 16, text_len: 12 }`
