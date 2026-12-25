# Spec Delta

## RENAMED Requirements

- FROM: `### Requirement: Only three start steps are required`
- TO: `### Requirement: Only some start steps are required`

## MODIFIED Requirements

### Requirement: Answers match their request by transaction id
Each Companion message SHALL be an OPACK dictionary with `_x` (transaction id), `_t` (1 event,
2 request, 3 response) and `_c` (content). An event and a request SHALL also have `_i`
(identifier); a response that the library sends SHALL have none. Each request and event SHALL get
the next value of a 32-bit counter that starts at a random value and skips 0. A response SHALL
answer the waiting request with the same `_x`. A response that no request waits for SHALL be
dropped.

#### Scenario: Two requests answered in reverse order
- **WHEN** two requests wait and the device answers the second one first
- **THEN** each call returns the answer with its own `_x`

#### Scenario: An answer nobody waits for
- **WHEN** the device sends a response whose `_x` matches no waiting request
- **THEN** the response is dropped and the connection stays open

#### Scenario: A response from the library
- **WHEN** the library answers a request of the device
- **THEN** the response has the `_x` of the request and no `_i`

#### Scenario: The counter wraps
- **WHEN** the last transaction id was 4,294,967,295 and the caller sends a request
- **THEN** the request has `_x` 1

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

### Requirement: Only some start steps are required
System info and session start SHALL be required: when one of them fails or reaches its time
limit, `connect` SHALL fail. Each other start request SHALL be optional: when it fails or gets no
answer within the connect step limit, it SHALL be skipped, and `connect` SHALL neither fail nor
start again.

#### Scenario: An older device that does not answer the touch start
- **WHEN** the device never answers `_touchStart`
- **THEN** `connect` returns a connected client after the connect step limit

#### Scenario: The session start fails
- **WHEN** the device answers `_sessionStart` with an error
- **THEN** `connect` fails with that error

#### Scenario: A device without the TV remote session
- **WHEN** the device answers `TVRCSessionStart` with an error
- **THEN** `connect` returns a connected client

### Requirement: The session id combines both sides
The library SHALL send its own session id, the service type `com.apple.tvremoteservices` and
`_btHP` false in the content of `_sessionStart`, and read the device's id from `_sid` in the
answer. The own id SHALL come from a counter of the process that starts at 1, adds 1 for each
connect and skips 0.
`session_id` SHALL return the device id shifted left by 32 bits, plus the own id. How a connect
that fails after the session started stops that session is in `connection-lifecycle`.

#### Scenario: The combined session id
- **WHEN** the library sent the own id 2 in `_sessionStart` and the device answers with `_sid` 1
- **THEN** `session_id` returns `(1 << 32) + 2`

#### Scenario: Two connects in one process
- **WHEN** a process connects two times
- **THEN** the `_sid` of the second `_sessionStart` is larger than the `_sid` of the first

#### Scenario: The content of the session start
- **WHEN** `connect` sends `_sessionStart`
- **THEN** its content has `_srvT`, `_sid` and `_btHP` as the boolean false

### Requirement: Close stops the session
`close` SHALL send its other stop messages and then `_sessionStop`, with the combined session
id in `_sid`, the integer 0 in `_btHP` and no service type. Its waits for answers SHALL take at
most `timeout` together. An error answer, no answer or a closed connection SHALL be ignored. A
stop request that was not sent in time SHALL stay queued or be queued again, with no wait. Then
the library SHALL send the rest of the outbox and close cleanly; see `connection-lifecycle`.

#### Scenario: The device ended the session itself
- **WHEN** `close` is called and the device answers `_sessionStop` with an error
- **THEN** `close` returns `Ok` and the connection closes

#### Scenario: The session stop has no service type
- **WHEN** `close` is called
- **THEN** the content of `_sessionStop` has `_sid`, `_btHP` as the integer 0 and not as a boolean, and no `_srvT`

#### Scenario: A stop request behind a blocked write
- **WHEN** the device does not read, `close` is called, and `TVRCSessionStop` is still in the outbox at its time limit
- **THEN** `close` goes on without its answer, and when the device reads again before the close it receives `TVRCSessionStop` before `_sessionStop`

### Requirement: Only some timeouts count as silent
A request that was never sent (`Error::SendTimeout`), the start requests of `connect` and the stop
requests of `close` SHALL NOT count toward `max_silent_timeouts`. Requests whose timeouts overlap
SHALL count as one: a timeout SHALL NOT count when another timeout was counted after its request
started.

#### Scenario: Two requests time out at the same time
- **WHEN** `max_silent_timeouts` is 2 and two requests sent together both get no answer
- **THEN** the connection stays open, and it closes only after one more request gets no answer

#### Scenario: A device that answers no close request
- **WHEN** `max_silent_timeouts` is 1, `close` is called and the device answers none of `TVRCSessionStop`, `_tiStop`, `_touchStop` and `_sessionStop`
- **THEN** `close` returns `Ok`, and `closed` does not return `Error::NoAnswer("requests")`

### Requirement: Unreadable device data does not close the connection
After pair verify, every received frame with a payload SHALL be decrypted first, whatever its type.
A frame that decrypts but is of a type other than encrypted OPACK, and a payload that is not valid
OPACK, SHALL be dropped, and the connection SHALL stay open. A request from the device that the
library does not know SHALL NOT close the connection; its answer is in "A request without a
handler gets an error answer".

#### Scenario: Invalid OPACK in a frame
- **WHEN** the device sends an encrypted frame whose payload is not valid OPACK
- **THEN** the frame is dropped and later requests still get their answers

## ADDED Requirements

### Requirement: The start messages follow the order of the iPhone remote
After pair verify the library SHALL queue, in this order and with no wait: `_systemInfo`,
`_sessionStart`, `TVRCSessionStart`; the `_iMC` registration; the `SiriStatus` registration and
`FetchSiriStatus`; `FetchAttentionState`, then the `TVSystemStatus` and the `SystemStatus`
registration; the `SupportedActions` registration and `FetchSupportedActionsEvent`; the
`NowPlayingInfo` registration and `FetchCurrentNowPlayingInfoEvent`.

#### Scenario: The power fetch comes before its registration
- **WHEN** `connect` sends its start messages
- **THEN** the device receives `FetchAttentionState` before the `_interest` event for `TVSystemStatus`

#### Scenario: The session start comes first
- **WHEN** `connect` sends its start messages
- **THEN** the device receives `_systemInfo`, `_sessionStart` and `TVRCSessionStart` first, in this order

#### Scenario: Each registration comes before its fetch
- **WHEN** `connect` sends its start messages
- **THEN** the device receives the `_interest` event for `NowPlayingInfo` before `FetchCurrentNowPlayingInfoEvent`, and the one for `SiriStatus` before `FetchSiriStatus`

### Requirement: Touch and text start after the TV remote session
The library SHALL send `_touchStart` and then `_tiStart` when `TVRCSessionStart` is answered, also
with an error. When `TVRCSessionStart` has no answer at the connect step limit, both SHALL be
sent then, and `connect` SHALL return without a wait for them. An answer to `_touchStart` or
`_tiStart` that comes after `connect` returned SHALL be dropped, as any response that no request
waits for.

#### Scenario: The device holds the session answer
- **WHEN** the device has not answered `TVRCSessionStart` yet
- **THEN** it has received neither `_touchStart` nor `_tiStart`

#### Scenario: A device without the TV remote session
- **WHEN** the device answers `TVRCSessionStart` with an error
- **THEN** the library sends `_touchStart` and `_tiStart`, and `connect` returns a connected client

#### Scenario: No answer to the TV remote session
- **WHEN** the device never answers `TVRCSessionStart` and the connect step limit is 5 s
- **THEN** `connect` returns a connected client after about 5 s, and the device then receives `_touchStart` and `_tiStart`

### Requirement: Each event registration is its own message
The library SHALL register for device events with one `_interest` event per event name, with the
name as the only entry of `_regEvents`. At connect it SHALL register `_iMC`, `SiriStatus`,
`TVSystemStatus`, `SystemStatus`, `SupportedActions` and `NowPlayingInfo`. It SHALL NOT register
`_siriEndpoint`. The library SHALL still answer a `_siriEndpoint` request that the device sends
(see `siri-voice-input`).

#### Scenario: Six registrations at connect
- **WHEN** `connect` is called
- **THEN** the device receives six `_interest` events, each with one name in `_regEvents` and no `_deregEvents`, and none of them names `_siriEndpoint`

#### Scenario: An endpoint request that was not registered
- **WHEN** the device sends a `_siriEndpoint` request
- **THEN** it gets the answer of `siri-voice-input`, and the receivers of `events()` get `Event::SiriEndpoint`

### Requirement: Requests carry _btHP
Each request that the library sends SHALL have the field `_btHP` with the boolean false, next to
`_i`, `_x`, `_t` and `_c`. This field is on the message, not in its content. An event and a
response SHALL NOT have it.

#### Scenario: A key request
- **WHEN** the caller presses a key over Companion
- **THEN** each `_hidC` request has `_btHP` false

#### Scenario: A touch event
- **WHEN** the caller sends a touch event
- **THEN** the `_hidT` event has no `_btHP`

#### Scenario: A response of the library
- **WHEN** the library answers a request of the device
- **THEN** the response has no `_btHP`

### Requirement: System info names the version and the service of the iPhone remote
`_systemInfo` SHALL have `_sv` "715.2" and `_clSrv` "com.apple.tvremoteservices". `_idsID` SHALL
be the pairing identifier of the credentials as text, or as data when the identifier is not
valid UTF-8.

#### Scenario: A pairing identifier that is text
- **WHEN** `connect` is called with credentials whose pairing identifier is a UUID in text form
- **THEN** `_systemInfo` has that text in `_idsID`, `_sv` "715.2" and `_clSrv` "com.apple.tvremoteservices"

#### Scenario: A pairing identifier that is not text
- **WHEN** `connect` is called with credentials whose pairing identifier is not valid UTF-8
- **THEN** `_systemInfo` has the bytes of the identifier in `_idsID` as data

### Requirement: A request without a handler gets an error answer
A request from the device that the library does not know SHALL get a response with the `_x` of
the request, `_rT` 0, `_ec` 58822, `_ed` "RPErrorDomain", an empty content, no `_em` and no `_i`,
as the iPhone remote answers a request without a handler. A request that has no `_x`, or whose
`_x` does not fit in 32 bits, SHALL get no answer. `_siriEndpoint` gets the same answer; see
`siri-voice-input`.

#### Scenario: An unknown request
- **WHEN** the device sends a request with an identifier that the library does not know
- **THEN** it gets a response with the `_x` of its request, `_ec` 58822 and `_ed` "RPErrorDomain", and the connection stays open

#### Scenario: A request without a transaction id
- **WHEN** the device sends an unknown request that has no `_x`
- **THEN** the library sends no answer and the connection stays open

### Requirement: Only the endpoint answer skips a full outbox
When the outbox is over its limit, the answer to a request that the library does not know SHALL
be dropped, so that a device cannot grow the outbox with requests. The answer to `_siriEndpoint`
SHALL still be queued then, because it skips the outbox size limit (see `siri-voice-input`).

#### Scenario: An unknown request with a full outbox
- **WHEN** the library reads a request that it does not know while the outbox is over 1 MiB
- **THEN** no answer is queued

#### Scenario: An endpoint request with a full outbox
- **WHEN** the library reads a `_siriEndpoint` request while the outbox is over 1 MiB
- **THEN** the answer is queued, and the receivers of `events()` get `Event::SiriEndpoint`

### Requirement: Close sends the stop messages of the iPhone remote
Before `_sessionStop`, `close` SHALL queue with no wait between them: `TVRCSessionStop`; the
`_interest` events that remove registrations; `_tiStop` when the text session is started (see
"The close knows whether the text session is started"); and `_touchStop` with the `_i` of the
`_touchStart` answer when that answer came in time and had one. It SHALL wait for the answers at
most 2 s, and not longer than `timeout`.

#### Scenario: Order of the close messages
- **WHEN** `close` is called on a connection whose touch and text sessions started
- **THEN** the device receives `TVRCSessionStop`, the `_interest` events with `_deregEvents`, `_tiStop`, `_touchStop` and then `_sessionStop`

#### Scenario: No touch id
- **WHEN** the device never answered `_touchStart` and `close` is called
- **THEN** no `_touchStop` is sent

#### Scenario: The device refused the text session
- **WHEN** the device answered each `_tiStart` with an error and `close` is called
- **THEN** no `_tiStop` is sent

#### Scenario: The device answers none of them
- **WHEN** the device answers no close message and `timeout` is 5 s
- **THEN** `_sessionStop` is sent about 2 s after the call, and `close` waits at most 5 s in all for answers

#### Scenario: A time limit below 2 s
- **WHEN** the device answers no close message and `timeout` is 1 s
- **THEN** `_sessionStop` is sent about 1 s after the call, and `close` does not wait for its answer

#### Scenario: The TV remote session got an error answer
- **WHEN** the device answered `TVRCSessionStart` with an error and `close` is called
- **THEN** the device still receives `TVRCSessionStop`

### Requirement: The close knows whether the text session is started
The text session SHALL count as started when the newest finished `_tiStart`, of the connect or of
a text call, was answered in time without an error. An error answer, no answer in time and a
`_tiStart` that was not sent SHALL give "not started". A `_tiStart` whose future was dropped
before it finished SHALL leave the state as it was.

#### Scenario: The newest text start got no answer
- **WHEN** the device answered the `_tiStart` of the connect, does not answer the `_tiStart` of a later text call within `timeout`, and `close` is called
- **THEN** no `_tiStop` is sent by `close`

#### Scenario: A text call that works after a failed connect start
- **WHEN** the device answered the `_tiStart` of the connect with an error, answers the `_tiStart` of a later text call without an error, and `close` is called
- **THEN** `close` sends `_tiStop`

#### Scenario: A dropped text call
- **WHEN** the device answered the `_tiStart` of the connect, the future of a later text call is dropped before its `_tiStart` is answered, and `close` is called
- **THEN** `close` sends `_tiStop`

### Requirement: The registrations are removed in the order of the iPhone remote
`close` SHALL send one `_interest` event with one name in `_deregEvents` for each of
`SupportedActions`, `NowPlayingInfo`, `SiriStatus` and `_iMC`, in this order. It SHALL send none
for `TVSystemStatus`, as the iPhone remote sends none, and none for `SystemStatus`.

#### Scenario: Four registrations removed
- **WHEN** `close` is called
- **THEN** the device receives four `_interest` events with `_deregEvents`, for `SupportedActions`, `NowPlayingInfo`, `SiriStatus` and `_iMC` in this order, each without `_regEvents`, and none for `TVSystemStatus` or `SystemStatus`

### Requirement: The close messages are sent one time
The library SHALL queue the close messages of a connection one time. A `close` call that comes
while another `close` runs SHALL send no message and SHALL return `Ok` when the connection is
closed.

#### Scenario: Two close calls at the same time
- **WHEN** two clones call `close` at the same time
- **THEN** the device receives one `TVRCSessionStop` and one `_sessionStop`, and both calls return `Ok` after the close

### Requirement: A dropped close still stops the session
When the future of `close` is dropped before it is done, the library SHALL queue at once each
close message that is not queued yet, with `_sessionStop` last and with no wait for answers, and
SHALL close the connection, as it does when the last clone is dropped.

#### Scenario: Close dropped while it waits
- **WHEN** the device answers no close message and the future of `close` is dropped 1 s after the call
- **THEN** the device receives `_sessionStop` after the other close messages, and the connection closes
