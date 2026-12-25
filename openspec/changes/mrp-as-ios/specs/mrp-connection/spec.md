# Spec Delta

## MODIFIED Requirements

### Requirement: Requests match answers by identifier
`mrp::Client::request` SHALL send any `Payload` with a new UUID as its request identifier, as
text in upper case, and return the first received message (`Envelope`) with the same identifier,
in upper or lower case. An answer with an error code that is not 0 SHALL fail with
`Error::Mrp(ratv_mrp::Error::Device { code, description })`; `ErrorCodes` names the known codes
(see `error-model`).

#### Scenario: An error answer
- **WHEN** the device answers a request with error code 35 (`CouldNotFindNowPlayingClient`)
- **THEN** the call fails with `Error::Mrp(Device { code: 35, .. })`

#### Scenario: Two requests at the same time
- **WHEN** two tasks call `request` at the same time and the device answers the second request first
- **THEN** the two requests have different UUID identifiers, and each call returns its own answer

#### Scenario: An answer in lower case
- **WHEN** the device answers a request with the identifier of the request in lower case
- **THEN** the call returns that answer

#### Scenario: An identifier that is not a UUID
- **WHEN** the device sends a message with the identifier `7`
- **THEN** no waiting request gets it, and a receiver of `messages()` gets it

### Requirement: Messages can be sent without a wait
`mrp::Client::send` SHALL queue any `Payload` without a request identifier. `Ok` SHALL only mean
that the message was queued. It SHALL fail with `Error::Closed`, `Error::QueueFull` or, for a
message over 4 MiB, `Error::InvalidArgument`, and then nothing is sent. The `mrp` module SHALL
re-export `Payload`, `proto` and `Envelope`, so own messages need only the `ratv` crate.

#### Scenario: An own message
- **WHEN** a caller calls `send` with a message from `proto` on a connected client
- **THEN** the call returns `Ok` and the device receives the message without a request identifier

### Requirement: Close sends TEARDOWN
`mrp::Client::close` and the drop of the last clone SHALL send the rest of the outbox, then
`SET_CONNECTION_STATE_MESSAGE` with the state `Disconnected`, then an RTSP TEARDOWN on the control
connection, then close the control, event and data connections at the same time. TEARDOWN and the
close SHALL take at most 1 s together. How a connection that ends with an error closes is in
`connection-lifecycle`.

#### Scenario: Close after a button press
- **WHEN** a caller presses a button and then calls `close`
- **THEN** the device receives the button message, then the `Disconnected` state, then TEARDOWN, and then all three connections close

#### Scenario: Drop of the last clone
- **WHEN** the last clone of a connected client is dropped
- **THEN** the device receives the `Disconnected` state and then TEARDOWN

#### Scenario: A connection that ends with an error
- **WHEN** the device closes the data connection
- **THEN** the library sends no `Disconnected` state

## ADDED Requirements

### Requirement: The device info names the client as iOS does
The `DEVICE_INFO` message of the connect SHALL carry the application bundle identifier
`com.apple.mediaremoted`, the last supported message type 139, the shared queue version 3, the
system media application `com.apple.Music`, the system podcast application `com.apple.podcasts`
and the system books application `com.apple.iBooks`, and SHALL NOT carry
`supportsExtendedMotion`. The unique identifier, the name and the build SHALL come from the
client options or their defaults.

#### Scenario: Connect
- **WHEN** a caller connects with default options
- **THEN** the device gets a device info with the bundle identifier `com.apple.mediaremoted`, last supported message type 139, shared queue version 3 and the three system applications, and without `supportsExtendedMotion`

### Requirement: The device info has no bundle version
The `DEVICE_INFO` message of the connect SHALL NOT carry an application bundle version.

#### Scenario: Connect
- **WHEN** a caller connects
- **THEN** the device info that the device gets has no application bundle version

### Requirement: The updates request does not ask for artwork
`CLIENT_UPDATES_CONFIG_MESSAGE` SHALL ask for now playing, volume and output device updates, and
SHALL NOT ask for artwork updates or system endpoint updates. The now playing value SHALL
still give the image id of an item, and `artwork` SHALL still return its image.

#### Scenario: Connect
- **WHEN** a caller connects
- **THEN** the device gets an updates request with `artworkUpdates` false and `nowPlayingUpdates`, `volumeUpdates` and `outputDeviceUpdates` true

#### Scenario: Image of an item
- **WHEN** the device sends an item with an image id after such a connect
- **THEN** `artwork_id` of the now playing value is set, and `artwork` returns the image

### Requirement: The updates request does not ask for keyboard updates
`CLIENT_UPDATES_CONFIG_MESSAGE` SHALL NOT ask for keyboard updates. `GET_KEYBOARD_SESSION_MESSAGE`
SHALL still be sent at connect, as "Start messages are not awaited" says.

#### Scenario: Connect
- **WHEN** a caller connects
- **THEN** the device gets an updates request with `keyboardUpdates` false, and a `GET_KEYBOARD_SESSION_MESSAGE`

### Requirement: Each MRP message carries a unique identifier
Every MRP message that the library sends SHALL carry a unique identifier in the header (field
85): a new UUID for each message, as 36 characters in upper case. This SHALL hold for requests,
for messages without an answer, for button events and for voice packets. The unique identifier
SHALL differ from the request identifier of the same message.

#### Scenario: A button event
- **WHEN** a caller presses a button
- **THEN** the down message and the up message each have a unique identifier, the two differ, and neither message has a request identifier

#### Scenario: A request
- **WHEN** a caller sends a playback command
- **THEN** the message has a request identifier and a unique identifier, and they are different UUIDs

#### Scenario: A voice packet
- **WHEN** a caller sends two Siri audio packets over MRP
- **THEN** each voice message has a unique identifier, and the two differ

### Requirement: The encoders of the protocol crate take both header identifiers
`encode`, `try_encode` and `encode_type` of `ratv-mrp` SHALL take a `Header` with the optional
fields `identifier` and `unique_identifier` and write each field that is set. `UuidText` SHALL
format 16 bytes as a UUID of 36 characters in upper case without an allocation.
`Envelope::identifier_uuid` SHALL return the 16 bytes of an identifier that is a UUID in upper
case, lower case or a mix, and `None` for any other identifier.

#### Scenario: Empty header
- **WHEN** a caller encodes a message with `Header::default()`
- **THEN** the message has no identifier and no unique identifier

#### Scenario: Round trip
- **WHEN** a message is encoded with the identifier `UuidText::new(bytes)` and decoded
- **THEN** `identifier_uuid()` returns `bytes`

#### Scenario: Not a UUID
- **WHEN** a decoded message has the identifier `item`
- **THEN** `identifier_uuid()` returns `None`

### Requirement: The protocol crate builds the Disconnected state
`messages::disconnected` of `ratv-mrp` SHALL build a `SetConnectionStateMessage` with the state
`Disconnected` (3).

#### Scenario: Build
- **WHEN** a caller builds `disconnected()`
- **THEN** the message has the state 3
