# Spec Delta

## MODIFIED Requirements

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

### Requirement: The start messages follow the order of the iPhone remote
After pair verify the library SHALL queue, in this order and with no wait: `_systemInfo`,
`_sessionStart`, `TVRCSessionStart`; the `MediaControlStatus` registration and
`FetchMediaControlStatus`; the `SiriStatus` registration and `FetchSiriStatus`;
`FetchAttentionState`, then the `TVSystemStatus` and the `SystemStatus` registration; the
`SupportedActions` registration and `FetchSupportedActionsEvent`; the `NowPlayingInfo`
registration and `FetchCurrentNowPlayingInfoEvent`.

#### Scenario: The power fetch comes before its registration
- **WHEN** `connect` sends its start messages
- **THEN** the device receives `FetchAttentionState` before the `_interest` event for `TVSystemStatus`

#### Scenario: The session start comes first
- **WHEN** `connect` sends its start messages
- **THEN** the device receives `_systemInfo`, `_sessionStart` and `TVRCSessionStart` first, in this order

#### Scenario: Each registration comes before its fetch
- **WHEN** `connect` sends its start messages
- **THEN** the device receives the `_interest` event for `NowPlayingInfo` before `FetchCurrentNowPlayingInfoEvent`, and the one for `SiriStatus` before `FetchSiriStatus`

#### Scenario: The media control fetch comes after its registration
- **WHEN** `connect` sends its start messages
- **THEN** the device receives the `_interest` event that registers `MediaControlStatus` before `FetchMediaControlStatus`, and both after `TVRCSessionStart` and before the `_interest` event for `SiriStatus`

### Requirement: Each event registration is its own message
The library SHALL register for device events with one `_interest` event per event name, with the
name as the only entry of `_regEvents`. At connect it SHALL register `MediaControlStatus`,
`SiriStatus`, `TVSystemStatus`, `SystemStatus`, `SupportedActions` and `NowPlayingInfo`, and the
three text event names (see "The connect registers the text events"). It SHALL NOT register
`_siriEndpoint`. The library SHALL still answer a `_siriEndpoint` request that the device sends
(see `siri-voice-input`).

#### Scenario: Six registrations at connect
- **WHEN** `connect` is called and the device answers `FetchMediaControlStatus` without an error and holds the answer to `TVRCSessionStart`
- **THEN** the device receives six `_interest` events, for `MediaControlStatus`, `SiriStatus`, `TVSystemStatus`, `SystemStatus`, `SupportedActions` and `NowPlayingInfo`, each with one name in `_regEvents` and no `_deregEvents`, before it answers `TVRCSessionStart`, and none of them names `_siriEndpoint` or `_iMC`

#### Scenario: Nine registrations at connect
- **WHEN** `connect` is called for a device that answers `FetchMediaControlStatus` without an error
- **THEN** the device receives nine `_interest` events, each with one name in `_regEvents` and no `_deregEvents`, and none of them names `_siriEndpoint` or `_iMC`

#### Scenario: An endpoint request that was not registered
- **WHEN** the device sends a `_siriEndpoint` request
- **THEN** it gets the answer of `siri-voice-input`, and the receivers of `events()` get `Event::SiriEndpoint`

### Requirement: The registrations are removed in the order of the iPhone remote
`close` SHALL send one `_interest` event with one name in `_deregEvents` for each of
`SupportedActions`, `NowPlayingInfo`, `SiriStatus`, `MediaControlStatus`, `_iMC`, `_tiStarted`,
`_tiStopped` and `_tiC`, in this order: `_iMC` only when the connection uses the legacy media
control form (see `playback-control`), and the last three only when the connect queued their
registration. It SHALL send none for `TVSystemStatus`, as the iPhone remote sends none, and none
for `SystemStatus`.

#### Scenario: Four registrations removed
- **WHEN** the device answers `_sessionStart` and `FetchMediaControlStatus` without an error and holds the answer to `TVRCSessionStart`, and the caller drops the future of `connect`
- **THEN** in the background the device receives four `_interest` events with `_deregEvents`, for `SupportedActions`, `NowPlayingInfo`, `SiriStatus` and `MediaControlStatus` in this order, each without `_regEvents`, and none for `TVSystemStatus`, `SystemStatus`, `_iMC`, `_tiStarted`, `_tiStopped` or `_tiC`

#### Scenario: Seven registrations removed
- **WHEN** `close` is called on a connection that uses the status form
- **THEN** the device receives seven `_interest` events with `_deregEvents`, for `SupportedActions`, `NowPlayingInfo`, `SiriStatus`, `MediaControlStatus`, `_tiStarted`, `_tiStopped` and `_tiC` in this order, each without `_regEvents`, and none for `TVSystemStatus`, `SystemStatus` or `_iMC`

#### Scenario: Eight registrations removed in the legacy form
- **WHEN** `close` is called on a connection that uses the legacy form
- **THEN** the device receives eight `_interest` events with `_deregEvents`, for `SupportedActions`, `NowPlayingInfo`, `SiriStatus`, `MediaControlStatus`, `_iMC`, `_tiStarted`, `_tiStopped` and `_tiC` in this order, each without `_regEvents`

## ADDED Requirements

### Requirement: _iMC is registered only in the legacy form
The library SHALL register `_iMC` only when the connection uses the legacy media control form
(see `playback-control`), with its own `_interest` event, sent when the form is set. In the
status form it SHALL NOT register `_iMC`, at connect or in `refresh`.

#### Scenario: The status form
- **WHEN** `connect` is called for a device that answers `FetchMediaControlStatus` without an error
- **THEN** no `_interest` event of the connection names `_iMC`

#### Scenario: Seven registrations in the legacy form
- **WHEN** `connect` is called and the device answers `FetchMediaControlStatus` with an error and holds the answer to `TVRCSessionStart`
- **THEN** the device receives the six `_interest` events of "Each event registration is its own message", and after its error answer one more with `_iMC` as the only name in `_regEvents`, before it answers `TVRCSessionStart`

#### Scenario: Ten registrations in the legacy form
- **WHEN** `connect` is called for a device that answers `FetchMediaControlStatus` with an error
- **THEN** the device receives ten `_interest` events, each with one name in `_regEvents` and no `_deregEvents`; one of them names `_iMC`, and none names `_siriEndpoint`
