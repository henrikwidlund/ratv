# Delta: connection-lifecycle

## MODIFIED Requirements

### Requirement: A Companion connect that fails at a start request closes in the background
A Companion connect that fails after the background task started, at a start request, SHALL drop its
client and return without a wait for the close. The task SHALL then close as when the last clone is
dropped: when the session started, it sends the close messages that `companion-connection` gives
for the state of the connection, with `_sessionStop` last; when the session did not start, it
sends no close message. It closes cleanly in the background within 1 s.

#### Scenario: A Companion start request fails after the session started
- **WHEN** the device answers `_sessionStart`, `TVRCSessionStart`, `_touchStart` with an `_i` and `_tiStart`, and then answers `_systemInfo` with an error
- **THEN** `connect` fails with that error without a wait for the close, and in the background the library sends `TVRCSessionStop`, the seven `_interest` events with `_deregEvents`, `_tiStop`, `_touchStop` and `_sessionStop` in this order, and closes the connection cleanly within about 1 s

#### Scenario: The session did not start
- **WHEN** the device answers `_sessionStart` with an error
- **THEN** `connect` fails with that error, and the device receives no `TVRCSessionStop`, no `_interest` event with `_deregEvents` and no `_sessionStop`

### Requirement: A dropped connect future closes the connection
When a `connect` future is dropped before it ends, a Companion connection SHALL close at once during
pair verify and else as when the client is dropped. MRP connections SHALL close at once, without
TEARDOWN.

A Companion session SHALL count as started once the library reads a valid `_sessionStart`
answer within the connect step limit, also while other start requests wait. A dropped `connect`
future SHALL then send the close messages that `companion-connection` gives for the state at
the drop.

#### Scenario: A canceled MRP connect
- **WHEN** a caller drops the future of `mrp::Client::connect` while it waits for the device info
- **THEN** all open connections close and no TEARDOWN is sent

#### Scenario: A canceled Companion connect before the session started
- **WHEN** the device holds the answer to `_sessionStart`, and the caller drops the future of `connect`
- **THEN** the connection closes, and the device receives no `TVRCSessionStop`, no `_interest` event with `_deregEvents` and no `_sessionStop`

#### Scenario: A session start answer without a session id
- **WHEN** the device answers `_sessionStart` without `_sid`
- **THEN** `connect` fails with the `InvalidField("_sid")` error, and the device receives no `TVRCSessionStop`, no `_interest` event with `_deregEvents` and no `_sessionStop`

#### Scenario: A canceled Companion connect before the text registration
- **WHEN** the device answers `_sessionStart` without an error and holds the answer to `TVRCSessionStart`, and the caller drops the future of `connect`
- **THEN** in the background the library sends `TVRCSessionStop`, the four `_interest` events with `_deregEvents` of `companion-connection` and `_sessionStop` in this order, and no `_tiStop`, no `_touchStop` and no `_interest` event for `_tiStarted`, `_tiStopped` or `_tiC`

#### Scenario: A canceled Companion connect after the text registration
- **WHEN** the device answers `_sessionStart`, `TVRCSessionStart` and `_touchStart` with an `_i` without an error, holds the answer to `_tiStart`, and the caller drops the future of `connect`
- **THEN** in the background the library sends `TVRCSessionStop`, the seven `_interest` events with `_deregEvents` of `companion-connection`, `_touchStop` and `_sessionStop` in this order, and no `_tiStop`
