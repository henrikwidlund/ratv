# companion-connection Specification

## Purpose

Carries requests, answers and events between the library and an Apple TV over the Companion
protocol: frames, encryption, the connect steps, the session and the event stream.

## Requirements

### Requirement: Companion frames have a type and a length
Each Companion frame SHALL start with a 4-byte header: one byte for the frame type and three bytes
for the payload length, big endian. After pair verify, the library SHALL send every message as an
encrypted OPACK frame (type 8). The encryption SHALL use keys from the pair-verify secret and the
header as additional data, and SHALL add a 16-byte tag after the payload. The cipher and its
counters are in `hap-pairing`.

#### Scenario: A request after pair verify
- **WHEN** a caller sends a request on a connected client
- **THEN** the device receives a frame of type 8 whose length is the OPACK message length plus 16

### Requirement: A test can act as the device
`ratv_companion::Connection::enable_device_encryption` SHALL turn on the same encryption with the
keys of the device side, so that a test can act as the device.

#### Scenario: A fake device reads a request
- **WHEN** a fake device turns on encryption with `enable_device_encryption` and the same pair-verify secret
- **THEN** it reads each encrypted frame that the client sends

### Requirement: The Companion connection does no I/O
`ratv_companion::Connection` SHALL do no I/O: the caller SHALL pass the received bytes in and write
the bytes from `take_transmit` itself.

#### Scenario: Bytes in and out
- **WHEN** a caller passes a received frame to the connection
- **THEN** `poll_frame` returns it, and the connection opened no socket

### Requirement: A frame without payload is read as plain
A received frame with a payload length of 0 SHALL be read as it is, without a tag, also when
encryption is on. An encrypted frame with a payload shorter than the 16-byte tag SHALL fail with
`ratv_companion::Error::FrameTooShort`.

#### Scenario: An empty frame from the device
- **WHEN** the device sends a frame of type `NO_OP` with no payload on an encrypted connection
- **THEN** the frame is read with an empty payload and the connection stays open

### Requirement: Received frames are limited to 1 MiB
A received frame with a payload length above 1 MiB (`DEFAULT_MAX_FRAME_LEN`) SHALL be refused with
`ratv_companion::Error::FrameTooLarge`. On a connected client this SHALL end the connection, and
`closed` SHALL return that error. `ratv_companion::Connection::with_max_frame_len` SHALL use another
limit.

#### Scenario: The device announces a 2 MiB frame
- **WHEN** a frame header from the device gives a payload length of 2 MiB
- **THEN** the connection closes and `closed` returns `Error::Companion(FrameTooLarge)`

### Requirement: A message that does not fit in one frame is not sent
A message whose encoded size is above `MAX_MESSAGE_LEN` (16,777,199 bytes: the 3-byte length limit
minus the tag) SHALL fail with `Error::Companion(FrameTooLarge)` before it is queued. Nothing SHALL
be sent and the connection SHALL stay open; `Error::is_too_large` is in `error-model`.
`ratv_companion::Connection::send` SHALL panic for a payload above `MAX_MESSAGE_LEN`, so a caller of
the protocol crate should check the size first.

#### Scenario: A too large own message
- **WHEN** a caller sends a request whose OPACK encoding is larger than `MAX_MESSAGE_LEN`
- **THEN** the call fails with `Error::Companion(FrameTooLarge)`, nothing is written, and later requests work

### Requirement: Answers match their request by transaction id
Each Companion message SHALL be an OPACK dictionary with `_x` (transaction id), `_t` (1 event,
2 request, 3 response) and `_c` (content). An event and a request SHALL also have `_i`
(identifier); a response that the library sends SHALL have none. Each request SHALL get the next
value of a counter that starts at a random value below 65,536. A response SHALL answer the
waiting request with the same `_x`. A response that no request waits for SHALL be dropped.

#### Scenario: Two requests answered in reverse order
- **WHEN** two requests wait and the device answers the second one first
- **THEN** each call returns the answer with its own `_x`

#### Scenario: An answer nobody waits for
- **WHEN** the device sends a response whose `_x` matches no waiting request
- **THEN** the response is dropped and the connection stays open

#### Scenario: A response from the library
- **WHEN** the library answers a request of the device
- **THEN** the response has the `_x` of the request and no `_i`

### Requirement: An error answer fails the request
A response that has an `_ec` or an `_em` field SHALL fail its request with
`Error::Companion(ratv_companion::Error::Device { code, domain, message })`, with the values of
`_ec`, `_ed` and `_em`. The connection SHALL stay open. See `error-model` for `Error::is_rejected`.

#### Scenario: The device does not know the app
- **WHEN** the device answers `_launchApp` with `_ec` -6727 and `_em` "App not found"
- **THEN** the call fails with a device error with code -6727 and message "App not found"

### Requirement: Connect runs pair verify and then the start requests
`companion::Client::connect` SHALL open a TCP connection, run HAP pair verify with the credentials,
turn on encryption, and then send these start messages at once, without waiting between them:
`_systemInfo`, `_touchStart`, `_sessionStart`, `TVRCSessionStart`, `_tiStart`, the `_interest`
event registration, `FetchAttentionState`, `FetchSupportedActionsEvent`,
`FetchCurrentNowPlayingInfoEvent` and `FetchSiriStatus`. It SHALL return after each of them was
answered or reached its time limit.

#### Scenario: A device that answers all start requests
- **WHEN** `connect` is called for a device that answers every start request
- **THEN** it returns a connected client after the last answer

#### Scenario: A device that does not know FetchSiriStatus
- **WHEN** the device answers `FetchSiriStatus` with an error
- **THEN** `connect` returns a connected client

### Requirement: The TV remote session starts before the fetches
The library SHALL send `TVRCSessionStart` before the `Fetch` requests of the connect, because
tvOS 26 answers them only after it.

#### Scenario: Order of the start messages
- **WHEN** `connect` sends its start messages
- **THEN** the device receives `TVRCSessionStart` before `FetchAttentionState`

### Requirement: Only three start steps are required
System info, session start and the event registration SHALL be required: when one of them fails or
reaches its time limit, `connect` SHALL fail. Each other start request SHALL be optional: when it
fails or gets no answer within the connect step limit, it SHALL be skipped, and `connect` SHALL
neither fail nor start again.

#### Scenario: An older device that does not answer the touch start
- **WHEN** the device never answers `_touchStart`
- **THEN** `connect` returns a connected client after the connect step limit

#### Scenario: The session start fails
- **WHEN** the device answers `_sessionStart` with an error
- **THEN** `connect` fails with that error

### Requirement: The session id combines both sides
The library SHALL send a random 32-bit session id and the service type `com.apple.tvremoteservices`
in `_sessionStart`, and read the device's id from `_sid` in the answer. `session_id` SHALL return
the device id shifted left by 32 bits, plus the own id. How a connect that fails after the session
started stops that session is in `connection-lifecycle`.

#### Scenario: The combined session id
- **WHEN** the library sent the own id 2 in `_sessionStart` and the device answers with `_sid` 1
- **THEN** `session_id` returns `(1 << 32) + 2`

### Requirement: Close stops the session
`close` SHALL send `_sessionStop` with the combined session id and wait at most `timeout` for the
answer. An error answer, no answer or a close of the connection while it waits SHALL be ignored.
A stop request that was not sent within `timeout` SHALL be queued again without a wait. After the
stop request, the library SHALL send the rest of the outbox and then close the connection cleanly.
The drop of the last clone and the clean close are in `connection-lifecycle`.

#### Scenario: The device ended the session itself
- **WHEN** `close` is called and the device answers `_sessionStop` with an error
- **THEN** `close` returns `Ok` and the connection closes

### Requirement: Silent timeouts close a dead connection
When `ClientOptions::max_silent_timeouts` requests in a row get no answer and the device sends no
data while each of them waits, the connection SHALL close and `closed` SHALL return
`Error::NoAnswer("requests")`. A value of 0 SHALL turn this off.

#### Scenario: One silent timeout with a limit of 1
- **WHEN** `max_silent_timeouts` is 1 and one request gets no answer while the device sends nothing
- **THEN** the request fails with `Error::NoAnswer` and `closed` returns `Error::NoAnswer("requests")`

#### Scenario: The check is off
- **WHEN** `max_silent_timeouts` is 0 and three requests in a row get no answer
- **THEN** the connection stays open

### Requirement: Only data during a request resets the silent count
The count of silent timeouts SHALL go back to 0 when a request gets an answer in time, also an
error answer, or when a request times out and data came from the device while it waited. Data that
comes between two requests SHALL NOT reset the count.

#### Scenario: Data between two silent requests
- **WHEN** `max_silent_timeouts` is 2, one request gets no answer, the device then sends an event, and the next request also gets no answer while the device sends nothing
- **THEN** the connection closes and `closed` returns `Error::NoAnswer("requests")`

#### Scenario: An answer between two silent requests
- **WHEN** `max_silent_timeouts` is 2, one request gets no answer, the next request gets its answer, and a third request gets no answer while the device sends nothing
- **THEN** the connection stays open

### Requirement: Only some timeouts count as silent
A request that was never sent (`Error::SendTimeout`), the start requests of `connect` and the stop
request of `close` SHALL NOT count toward `max_silent_timeouts`. Requests whose timeouts overlap
SHALL count as one: a timeout SHALL NOT count when another timeout was counted after its request
started.

#### Scenario: Two requests time out at the same time
- **WHEN** `max_silent_timeouts` is 2 and two requests sent together both get no answer
- **THEN** the connection stays open, and it closes only after one more request gets no answer

### Requirement: Callers can send their own messages
`companion::Client::request` SHALL send any message that implements `Outgoing` and return the raw
answer payload, to be read with `Message::decode`. `send_event` SHALL queue a message without a wait
for an answer; `Ok` SHALL only mean that it was queued. It SHALL fail with `Error::Closed`,
`Error::QueueFull` or a too large message error, and then nothing is sent. The `companion` module
SHALL re-export `Message`, `MessageType`, `Outgoing` and `opack`, so own messages need only the
`ratv` crate.

#### Scenario: An own request
- **WHEN** a caller sends its own `Outgoing` request and the device answers
- **THEN** `Message::decode` on the returned payload gives the answer with the same `_x`

### Requirement: Events from the device go to a broadcast channel
`events` SHALL return a receiver of the known device events (`Event`): media control flags, power
state, text input started and stopped, screen changed, Siri status and Siri endpoint. The channel
SHALL hold 32 events; a receiver that reads too slowly SHALL get `RecvError::Lagged`. Unknown events
SHALL be dropped. For the `ScreenChanged` event that answers the fetch of the connect, see
`device-services`.

#### Scenario: The screen changes
- **WHEN** the device sends a `SupportedActions` event after connect
- **THEN** each receiver gets `Event::ScreenChanged` with the value of `GuideSupportedKey`

### Requirement: Unreadable device data does not close the connection
After pair verify, every received frame with a payload SHALL be decrypted first, whatever its type.
A frame that decrypts but is of a type other than encrypted OPACK, a payload that is not valid
OPACK, and a request from the device that the library does not know SHALL be dropped, and the
connection SHALL stay open. A request from the device SHALL NOT be answered, except `_siriEndpoint`
(see `siri-voice-input`).

#### Scenario: Invalid OPACK in a frame
- **WHEN** the device sends an encrypted frame whose payload is not valid OPACK
- **THEN** the frame is dropped and later requests still get their answers

### Requirement: A frame that cannot be decrypted ends the connection
An encrypted frame that cannot be decrypted, and an encrypted frame shorter than the 16-byte tag,
SHALL end the connection. `closed` SHALL return that error: `Error::Companion(Hap(Decrypt))` or
`Error::Companion(FrameTooShort)`.

#### Scenario: A frame with a wrong tag
- **WHEN** the device sends an encrypted frame whose tag does not match
- **THEN** the connection closes and `closed` returns `Error::Companion(Hap(Decrypt))`

### Requirement: A connection can run on a given stream
`companion::Client::connect_stream` SHALL do what `connect` does on a stream the caller opened, for
example an in-memory stream to a fake device. How it acts on a stall is in `connection-lifecycle`.
`pair_stream` SHALL pair on a given stream (see `hap-pairing`).

#### Scenario: A fake device on an in-memory stream
- **WHEN** a test calls `connect_stream` with one end of an in-memory stream and a fake device on the other end
- **THEN** it returns a connected client that works like one from `connect`

### Requirement: A newer connection with the same credentials ends the older one
When the Apple TV ends a Companion connection, the client SHALL close, and `closed` SHALL return
`Error::Disconnected`. The Apple TV closes an open Companion connection when a new one connects
with the same credentials. A caller should share one client with `clone` instead of a second
`connect`.

#### Scenario: A second connect with the same credentials
- **WHEN** a second client connects with the credentials of an open client
- **THEN** the device closes the first connection, and `closed` of the first client returns `Error::Disconnected`
