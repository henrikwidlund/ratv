# Spec Delta

## MODIFIED Requirements

### Requirement: Connect runs pair verify and then the start requests
`companion::Client::connect` SHALL open a TCP connection, run HAP pair verify with the credentials,
turn on encryption, and then send these start messages at once:
`_systemInfo`, `_touchStart`, `_sessionStart`, `TVRCSessionStart`, `_tiStart`, the `_interest`
event registration, `FetchMediaControlStatus`, `FetchAttentionState`,
`FetchSupportedActionsEvent`, `FetchCurrentNowPlayingInfoEvent` and `FetchSiriStatus`. It SHALL
return after each of them was answered or reached its time limit.

#### Scenario: A device that answers all start requests
- **WHEN** `connect` is called for a device that answers every start request
- **THEN** it returns a connected client after the last answer

#### Scenario: A device that does not know FetchSiriStatus
- **WHEN** the device answers `FetchSiriStatus` with an error
- **THEN** `connect` returns a connected client

#### Scenario: The text registrations are start messages
- **WHEN** `connect` is called
- **THEN** its start messages also include the text registrations of "The connect registers the text events"

#### Scenario: The media control fetch comes after its registration
- **WHEN** `connect` sends its start messages
- **THEN** the device receives the `_interest` event that registers `MediaControlStatus` before `FetchMediaControlStatus`, and both after `TVRCSessionStart`

### Requirement: Only some start steps are required
System info and session start SHALL be required: when one of them fails or reaches its time
limit, `connect` SHALL fail. Each other start request SHALL be optional: when it fails or gets no
answer within the connect step limit, it SHALL be skipped, and `connect` SHALL neither fail nor
start again. The `_iMC` registration of the legacy media control form (see `playback-control`)
SHALL be optional too.

#### Scenario: An older device that does not answer the touch start
- **WHEN** the device never answers `_touchStart`
- **THEN** `connect` returns a connected client after the connect step limit

#### Scenario: The session start fails
- **WHEN** the device answers `_sessionStart` with an error
- **THEN** `connect` fails with that error

#### Scenario: A device without the TV remote session
- **WHEN** the device answers `TVRCSessionStart` with an error
- **THEN** `connect` returns a connected client

#### Scenario: A device that does not know FetchMediaControlStatus
- **WHEN** the device answers `FetchMediaControlStatus` with an error
- **THEN** `connect` returns a connected client

#### Scenario: A device that does not answer FetchMediaControlStatus
- **WHEN** the device never answers `FetchMediaControlStatus`
- **THEN** `connect` returns a connected client after the connect step limit, and not later

## ADDED Requirements

### Requirement: The media control registrations follow the form
The connect SHALL register the event `MediaControlStatus` in every case. It SHALL register
`_iMC` only when the connection uses the legacy media control form (see `playback-control`),
with an `_interest` event that names only `_iMC`, sent when the form is set. In the status form
the library SHALL NOT register `_iMC`, at connect or in `refresh`.

#### Scenario: The status form
- **WHEN** `connect` is called for a device that answers `FetchMediaControlStatus` without an error
- **THEN** no `_interest` event of the connection names `_iMC`

#### Scenario: The legacy form
- **WHEN** `connect` is called for a device that answers `FetchMediaControlStatus` with an error
- **THEN** the device receives one `_interest` event with `_iMC` as the only name in `_regEvents`, after the error answer

### Requirement: Close removes the media control registrations
When `close` removes the event registrations of the connection, it SHALL remove
`MediaControlStatus` after `SiriStatus`, as the iPhone remote does. It SHALL then remove `_iMC`
when the connection uses the legacy media control form (see `playback-control`), and not in any
other case. Each removal SHALL be its own `_interest` event with one name in `_deregEvents`.

#### Scenario: Close in the status form
- **WHEN** `close` is called on a connection that uses the status form
- **THEN** the device receives an `_interest` event with `_deregEvents` for `MediaControlStatus`, and none that names `_iMC`

#### Scenario: Close in the legacy form
- **WHEN** `close` is called on a connection that uses the legacy form
- **THEN** the device receives an `_interest` event with `_deregEvents` for `_iMC`, after the one for `MediaControlStatus`
