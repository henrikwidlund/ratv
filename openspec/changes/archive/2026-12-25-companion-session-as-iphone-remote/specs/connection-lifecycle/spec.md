# Spec Delta

## MODIFIED Requirements

### Requirement: The session stop skips the outbox limit
The Companion close messages of `close` and of the drop of the last clone SHALL be queued also
when the outbox is full: `TVRCSessionStop`, the `_interest` events that remove the
registrations, `_tiStop`, `_touchStop` and `_sessionStop`. Which of them a close sends is in
`companion-connection`. The other messages that skip the limit are in `keys-and-touch` and
`siri-voice-input`.

#### Scenario: Close with a full outbox
- **WHEN** the Companion outbox is full and `close` is called
- **THEN** `TVRCSessionStop` and `_sessionStop` are still queued and sent when the device reads

### Requirement: Drop of the last clone closes in the background
When the last clone of a client is dropped, the background task SHALL close as for `close`, in the
background, while the runtime runs, without a wait for the answers to the Companion close
messages. A task that still runs 1 s after the drop SHALL be dropped, which drops its sockets.
Some guards hold a clone and so keep the connection open: see `keys-and-touch` and
`siri-voice-input`.

#### Scenario: Drop of the last clone
- **WHEN** the last clone of a client is dropped while the runtime runs
- **THEN** within about 1 s the connection closes, and the device sees a normal close, not a reset

#### Scenario: Close messages of a drop
- **WHEN** the last clone of a Companion client is dropped
- **THEN** the device receives the same close messages as for `close`, in the same order, with `_sessionStop` last

### Requirement: A Companion connect that fails at a start request closes in the background
A Companion connect that fails after the background task started, at a start request, SHALL drop its
client and return without a wait for the close. The task SHALL then close as when the last clone is
dropped: when the session started, it sends the close messages that `companion-connection` gives
for the state of the connection, with `_sessionStop` last; when the session did not start, it
sends no close message. It closes cleanly in the background within 1 s.

#### Scenario: A Companion start request fails after the session started
- **WHEN** the device answers `_sessionStart`, `TVRCSessionStart`, `_touchStart` with an `_i` and `_tiStart`, and then answers `_systemInfo` with an error
- **THEN** `connect` fails with that error without a wait for the close, and in the background the library sends `TVRCSessionStop`, the four `_interest` events with `_deregEvents`, `_tiStop`, `_touchStop` and `_sessionStop` in this order, and closes the connection cleanly within about 1 s

#### Scenario: The session did not start
- **WHEN** the device answers `_sessionStart` with an error
- **THEN** `connect` fails with that error, and the device receives no `TVRCSessionStop`, no `_interest` event with `_deregEvents` and no `_sessionStop`
