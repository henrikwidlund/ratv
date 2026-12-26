# Spec Delta

## MODIFIED Requirements

### Requirement: Companion refresh checks the connection only with a fetch the device answers
`companion::Client::refresh` SHALL ask for the media control flags: with
`FetchMediaControlStatus` in the status form, and with the `_iMC` registration in the legacy
form (see `playback-control`). It SHALL also send the now playing fetch, or the power state
fetch when the now playing fetch of the connect got no answer in time, or no fetch when neither
got an answer. `refresh_checks_connection` SHALL be false only in the last case, and SHALL NOT
change after the connect.

#### Scenario: Device without a now playing answer
- **WHEN** the device did not answer the now playing fetch during connect but answered the power state fetch
- **THEN** `refresh` sends the power state fetch, not the now playing fetch, and `refresh_checks_connection` is true

#### Scenario: Device answers neither fetch
- **WHEN** the device answered neither fetch during connect
- **THEN** `refresh` only asks for the flags and does not wait for an answer, and `refresh_checks_connection` is false

#### Scenario: Refresh in the status form
- **WHEN** the connection uses the status form and the caller calls `refresh`
- **THEN** the device gets `FetchMediaControlStatus` and no `_interest` event for `_iMC`

#### Scenario: Refresh in the legacy form
- **WHEN** the connection uses the legacy form and the caller calls `refresh`
- **THEN** the device gets an `_interest` event that registers `_iMC`, and no `FetchMediaControlStatus`

#### Scenario: The flags request cannot be queued
- **WHEN** the outbox is full and the caller calls `refresh`
- **THEN** `refresh` fails with `Error::QueueFull` in both forms and sends no fetch

### Requirement: Companion refresh returns with the now playing answer
Unless the device answered with an error, the Companion now playing value SHALL hold the answer
to the now playing fetch of `companion::Client::refresh` when the call returns. The device may not
send a paused item; then the value stays as it was. The call SHALL NOT wait for the flags, which
come as an `Event::MediaControl` (from `_iMC` in the legacy form, from the
`FetchMediaControlStatus` answer in the status form). A flags fetch without an answer SHALL NOT
count toward `max_silent_timeouts`.

#### Scenario: Now playing answer
- **WHEN** the device answers the now playing fetch of `refresh` with an item
- **THEN** the Companion now playing value has that item when `refresh` returns

#### Scenario: Flags in the legacy form
- **WHEN** the connection uses the legacy form and the device sends `_iMC` after the registration of `refresh`
- **THEN** the receivers of `events()` get one `Event::MediaControl`, and `refresh` did not wait for it

#### Scenario: Flags in the status form
- **WHEN** the connection uses the status form and the device answers the `FetchMediaControlStatus` of `refresh` after `refresh` returned
- **THEN** the receivers of `events()` get one `Event::MediaControl`

#### Scenario: The flags fetch gets no answer
- **WHEN** the connection uses the status form, `max_silent_timeouts` is 1, and the device answers the now playing fetch of `refresh` but not `FetchMediaControlStatus`
- **THEN** `refresh` returns `Ok` and the connection stays open

#### Scenario: Two refresh calls
- **WHEN** the connection uses the status form, the caller calls `refresh` two times, and the device answers only the second `FetchMediaControlStatus`, with `MediaControlFlags` 0x0003
- **THEN** `media_controls` has `PLAY` and `PAUSE` set, and the receivers of `events()` get one `Event::MediaControl`
