# Spec Delta

## MODIFIED Requirements

### Requirement: A Companion connect that fails at a start request closes in the background
A Companion connect that fails after the background task started, at a start request, SHALL drop its
client and return without a wait for the close. The task SHALL then close as when the last clone is
dropped: when the session started, it sends the close messages that `companion-connection` gives
for the state of the connection, with `_sessionStop` last; when the session did not start, it
sends no close message. It closes cleanly in the background within 1 s.

#### Scenario: A Companion start request fails after the session started
- **WHEN** the device answers `_sessionStart`, `TVRCSessionStart`, `_touchStart` with an `_i`, `_tiStart` and `FetchMediaControlStatus` without an error, and then answers `_systemInfo` with an error
- **THEN** `connect` fails with that error without a wait for the close, and in the background the library sends `TVRCSessionStop`, the seven `_interest` events with `_deregEvents` of the status form, `_tiStop`, `_touchStop` and `_sessionStop` in this order, and closes the connection cleanly within about 1 s

#### Scenario: A Companion start request fails in the legacy form
- **WHEN** the device answers `_sessionStart`, `TVRCSessionStart`, `_touchStart` with an `_i` and `_tiStart`, answers `FetchMediaControlStatus` with an error or not at all, and answers `_systemInfo` with an error
- **THEN** `connect` fails with the `_systemInfo` error, and in the background the library sends `TVRCSessionStop`, eight `_interest` events with `_deregEvents`, with `_iMC` after `MediaControlStatus`, `_tiStop`, `_touchStop` and `_sessionStop` in this order

#### Scenario: The session did not start
- **WHEN** the device answers `_sessionStart` with an error
- **THEN** `connect` fails with that error, and the device receives no `TVRCSessionStop`, no `_interest` event with `_deregEvents` and no `_sessionStop`
