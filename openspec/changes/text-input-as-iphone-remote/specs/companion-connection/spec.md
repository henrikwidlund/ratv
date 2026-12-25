# Delta: companion-connection

## MODIFIED Requirements

### Requirement: Events from the device go to a broadcast channel
`events` SHALL return a receiver of the known device events (`Event`): media control flags, power
state, text input started, stopped and changed, screen changed, Siri status and Siri endpoint.
The channel SHALL hold 32 events; a receiver that reads too slowly SHALL get
`RecvError::Lagged`. Unknown events SHALL be dropped. For the `ScreenChanged` event that answers
the fetch of the connect, see `device-services`.

#### Scenario: The screen changes
- **WHEN** the device sends a `SupportedActions` event after connect
- **THEN** each receiver gets `Event::ScreenChanged` with the value of `GuideSupportedKey`

#### Scenario: The text of the device changes
- **WHEN** the device sends a `_tiC` event with a `_tiD`
- **THEN** each receiver gets `Event::TextInputChanged`

### Requirement: Only some timeouts count as silent
A request that was never sent (`Error::SendTimeout`), the start requests of `connect`, a
`_tiStart` that a text call sends and the stop requests of `close` SHALL NOT count toward
`max_silent_timeouts`. Requests whose timeouts overlap SHALL count as one: a timeout SHALL NOT
count when another timeout was counted after its request started.

#### Scenario: Two requests time out at the same time
- **WHEN** `max_silent_timeouts` is 2 and two requests sent together both get no answer
- **THEN** the connection stays open, and it closes only after one more request gets no answer

#### Scenario: A device that answers no close request
- **WHEN** `max_silent_timeouts` is 1, `close` is called and the device answers none of `TVRCSessionStop`, `_tiStop`, `_touchStop` and `_sessionStop`
- **THEN** `close` returns `Ok`, and `closed` does not return `Error::NoAnswer("requests")`

#### Scenario: A text session start without an answer
- **WHEN** `max_silent_timeouts` is 1, no `_tiStart` was answered, the device sends nothing, and a `text` call fails with `Error::NoAnswer`
- **THEN** the connection stays open

### Requirement: The close knows whether the text session is started
The text session SHALL count as started when a `_tiStart`, of the connect or of a text call, was
answered in time without an error; it SHALL then stay started until the close. An error answer,
no answer in time and a `_tiStart` that was not sent SHALL give "not started". A text call whose
future is dropped SHALL NOT stop its `_tiStart`: an answer in time SHALL still count. A
`_tiStart` that still waits for its answer when `close` is called SHALL count as not started.

#### Scenario: The newest text start got no answer
- **WHEN** the device answered the `_tiStart` of the connect with an error, does not answer the `_tiStart` of a later text call within `timeout`, and `close` is called
- **THEN** no `_tiStop` is sent by `close`

#### Scenario: A text call that works after a failed connect start
- **WHEN** the device answered the `_tiStart` of the connect with an error, answers the `_tiStart` of a later text call without an error, and `close` is called
- **THEN** `close` sends `_tiStop`

#### Scenario: A dropped text call
- **WHEN** the device answered the `_tiStart` of the connect with an error, the future of a later text call is dropped before its `_tiStart` is answered, the device then answers it in time without an error, and `close` is called
- **THEN** `close` sends `_tiStop`

#### Scenario: Text calls after a good connect
- **WHEN** the device answered the `_tiStart` of the connect without an error, text calls are made, and `close` is called
- **THEN** the text calls sent no `_tiStart`, and `close` sends `_tiStop`

#### Scenario: A start that still waits at the close
- **WHEN** the device answered the `_tiStart` of the connect with an error, a text call has sent `_tiStart`, and `close` is called before the answer and before the time limit
- **THEN** no `_tiStop` is sent by `close`

### Requirement: Connect runs pair verify and then the start requests
`companion::Client::connect` SHALL open a TCP connection, run HAP pair verify with the credentials,
turn on encryption, and then send its start messages. It SHALL return after each start request
was answered or the connect step limit passed. The limit SHALL be counted one time, from the
moment the first start message is queued. The start messages and their order are in "The start
messages follow the order of the iPhone remote" and in "Touch and text start after the TV remote
session".

#### Scenario: A device that answers all start requests
- **WHEN** `connect` is called for a device that answers every start request
- **THEN** it returns a connected client after the last answer

#### Scenario: A device that does not know FetchSiriStatus
- **WHEN** the device answers `FetchSiriStatus` with an error
- **THEN** `connect` returns a connected client

#### Scenario: The text registrations are start messages
- **WHEN** `connect` is called
- **THEN** its start messages also include the text registrations of "The connect registers the text events"

### Requirement: Each event registration is its own message
The library SHALL register for device events with one `_interest` event per event name, with the
name as the only entry of `_regEvents`. At connect it SHALL register `_iMC`, `SiriStatus`,
`TVSystemStatus`, `SystemStatus`, `SupportedActions` and `NowPlayingInfo`, and the three text
event names (see "The connect registers the text events"). It SHALL NOT register
`_siriEndpoint`. The library SHALL still answer a `_siriEndpoint` request that the device sends
(see `siri-voice-input`).

#### Scenario: Six registrations at connect
- **WHEN** `connect` is called and the device holds the answer to `TVRCSessionStart`
- **THEN** the device receives six `_interest` events, for `_iMC`, `SiriStatus`, `TVSystemStatus`, `SystemStatus`, `SupportedActions` and `NowPlayingInfo`, each with one name in `_regEvents` and no `_deregEvents`, before it answers `TVRCSessionStart`, and none of them names `_siriEndpoint`

#### Scenario: Nine registrations at connect
- **WHEN** `connect` is called
- **THEN** the device receives nine `_interest` events, each with one name in `_regEvents` and no `_deregEvents`, and none of them names `_siriEndpoint`

#### Scenario: An endpoint request that was not registered
- **WHEN** the device sends a `_siriEndpoint` request
- **THEN** it gets the answer of `siri-voice-input`, and the receivers of `events()` get `Event::SiriEndpoint`

### Requirement: Close sends the stop messages of the iPhone remote
Before `_sessionStop`, `close` SHALL queue with no wait between them: `TVRCSessionStop`; the
`_interest` events that remove registrations, with the three text event names last when they are
sent; `_tiStop` when the text session is started (see "The close knows whether the text session
is started"); and `_touchStop` with the `_i` of the `_touchStart` answer when that answer came
in time and had one. It SHALL wait for the answers at most 2 s, and not longer than `timeout`.

#### Scenario: Order of the close messages
- **WHEN** `close` is called on a connection whose touch and text sessions started
- **THEN** the device receives `TVRCSessionStop`, the `_interest` events with `_deregEvents` (the ones for `_tiStarted`, `_tiStopped` and `_tiC` last), `_tiStop`, `_touchStop` and then `_sessionStop`

#### Scenario: No touch id
- **WHEN** the device never answered `_touchStart` and `close` is called
- **THEN** no `_touchStop` is sent

#### Scenario: The device refused the text session
- **WHEN** the device answered each `_tiStart` with an error and `close` is called
- **THEN** no `_tiStop` is sent, and the `_interest` events that remove `_tiStarted`, `_tiStopped` and `_tiC` are still sent

#### Scenario: The device answers none of them
- **WHEN** the device answers no close message and `timeout` is 5 s
- **THEN** `_sessionStop` is sent about 2 s after the call, and `close` waits at most 5 s in all for answers

#### Scenario: A time limit below 2 s
- **WHEN** the device answers no close message and `timeout` is 1 s
- **THEN** `_sessionStop` is sent about 1 s after the call, and `close` does not wait for its answer

#### Scenario: The TV remote session got an error answer
- **WHEN** the device answered `TVRCSessionStart` with an error and `close` is called
- **THEN** the device still receives `TVRCSessionStop`

### Requirement: The registrations are removed in the order of the iPhone remote
`close` SHALL send one `_interest` event with one name in `_deregEvents` for each of
`SupportedActions`, `NowPlayingInfo`, `SiriStatus`, `_iMC`, `_tiStarted`, `_tiStopped` and `_tiC`,
in this order, the last three only when the connect queued their registration. It SHALL send none
for `TVSystemStatus`, as the iPhone remote sends none, and none for `SystemStatus`.

#### Scenario: Four registrations removed
- **WHEN** the device answers `_sessionStart` without an error and holds the answer to `TVRCSessionStart`, and the caller drops the future of `connect`
- **THEN** in the background the device receives four `_interest` events with `_deregEvents`, for `SupportedActions`, `NowPlayingInfo`, `SiriStatus` and `_iMC` in this order, each without `_regEvents`, and none for `TVSystemStatus`, `SystemStatus`, `_tiStarted`, `_tiStopped` or `_tiC`

#### Scenario: Seven registrations removed
- **WHEN** `close` is called
- **THEN** the device receives seven `_interest` events with `_deregEvents`, for `SupportedActions`, `NowPlayingInfo`, `SiriStatus`, `_iMC`, `_tiStarted`, `_tiStopped` and `_tiC` in this order, each without `_regEvents`, and none for `TVSystemStatus` or `SystemStatus`

## ADDED Requirements

### Requirement: The connect registers the text events
Right before the `_tiStart` of the connect, the library SHALL register `_tiStarted`,
`_tiStopped` and `_tiC`, in this order, each with its own `_interest` event, also when that
`_tiStart` then fails. A text call SHALL NOT register them.

#### Scenario: The text events are registered before the text start
- **WHEN** `connect` is called
- **THEN** the device receives the `_interest` events for `_tiStarted`, `_tiStopped` and `_tiC`, in this order, right before `_tiStart`

#### Scenario: The text start fails
- **WHEN** the device answers the `_tiStart` of the connect with an error, and a later text call sends `_tiStart`
- **THEN** the text call sends no `_interest` event
