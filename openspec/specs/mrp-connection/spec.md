# mrp-connection Specification

## Purpose

Carries Media Remote Protocol (MRP) messages between the library and an Apple TV over AirPlay 2:
the control, event and data connections, the connect steps, keep-alive, requests and the message
stream.

## Requirements

### Requirement: Connect sets up three AirPlay connections
`mrp::Client::connect` SHALL connect to the AirPlay port and run HAP pair verify on this control
connection. Then it SHALL send SETUP for the event connection, open the event connection on the
port of the answer, send RECORD and SETUP of the data stream together, and open the data connection
on the port of the answer. After pair verify, all three connections SHALL be encrypted with keys
from the pair-verify secret. Each RTSP and HTTP request SHALL carry the `User-Agent` header
`AirPlay/550.10`.

#### Scenario: A device that answers every step
- **WHEN** `connect` is called with valid credentials
- **THEN** the library holds an open control, event and data connection to the device

### Requirement: Connect checks each control answer
During connect, a pair-verify, SETUP or RECORD answer with a status other than 200 SHALL fail the
connect with `Error::Airplay(Status)` with that status, unless the rules for a password challenge
apply. A status 401 that is not a password challenge, for a request without an `Authorization` header,
SHALL fail the connect with `Error::Airplay(Status(401))`, with or without a password set. A SETUP answer without the port SHALL fail it with
`Error::Airplay(MissingField)`.

#### Scenario: RECORD is refused
- **WHEN** the device answers RECORD with status 500
- **THEN** `connect` fails with `Error::Airplay(Status(500))`

#### Scenario: Challenge with another scheme
- **WHEN** the device answers the first SETUP with status 401 and `WWW-Authenticate: Basic realm="airplay"`
- **THEN** `connect` fails with `Error::Airplay(Status(401))`

#### Scenario: Digest challenge with qop
- **WHEN** the device answers the first SETUP with status 401 and a Digest challenge that has `qop="auth"`
- **THEN** `connect` fails with `Error::Airplay(Status(401))`

### Requirement: Connect ends with the device info
After the data connection is open, the library SHALL send `DEVICE_INFO` as the first MRP message,
with an identifier, and SHALL wait for the device info of the device before it sends any other MRP
message. Messages that come in the same read as the device info SHALL be applied, not dropped.
`connect` SHALL return after the device info came.

#### Scenario: Now playing data in the same read
- **WHEN** the device sends its device info and a now playing update in one read
- **THEN** `connect` returns and the update is not lost

### Requirement: Start messages are not awaited
After the device info, the library SHALL send `SET_CONNECTION_STATE_MESSAGE`,
`CLIENT_UPDATES_CONFIG_MESSAGE`, `GET_KEYBOARD_SESSION_MESSAGE` and, when the device info names an
output device, the volume, mute and volume capability queries for it. Each of them SHALL have an
identifier, except `SET_CONNECTION_STATE_MESSAGE`. `connect` SHALL NOT wait for their answers.

#### Scenario: A device that answers late
- **WHEN** the device answers `CLIENT_UPDATES_CONFIG_MESSAGE` only after 2 s
- **THEN** `connect` has already returned a connected client

### Requirement: Event requests are answered with 200
Every request that the device sends on the event connection SHALL be answered with an empty `200 OK`
response with `Content-Length: 0`, `Audio-Latency: 0` and the `CSeq` and `Server` headers of the
request, also while connect waits for an answer on the control connection.

#### Scenario: The device sends an event before it answers RECORD
- **WHEN** the device sends a request on the event connection before it answers RECORD
- **THEN** the library answers it with 200 and then reads the RECORD answer

### Requirement: The data stream carries length-prefixed MRP messages
Each data stream message SHALL have a 32-byte header with its total size, its type (`sync` or
`rply`) and a sequence number. The library SHALL answer each `sync` with an empty `rply` with the
same sequence number and skip each `rply`. A message of any other type SHALL be read like a
`sync` message, with no reply. A payload SHALL be a binary plist `{params: {data: ...}}`, where
`data` holds MRP messages, each prefixed with its length as a varint.

#### Scenario: A sync message from the device
- **WHEN** the device sends a `sync` message with sequence number 7
- **THEN** the library sends a `rply` message with sequence number 7 and reads the MRP messages of the payload

### Requirement: Data stream send skips empty input and panics above u32::MAX
`DataStream::send` SHALL send nothing when its input is empty. It SHALL panic when the message with
its header and plist is larger than `u32::MAX` bytes.

#### Scenario: Empty input
- **WHEN** a caller calls `DataStream::send` with an empty slice
- **THEN** nothing is queued and the sequence number does not change

### Requirement: Data stream messages are limited to 4 MiB
A data stream message whose header gives a size below 32 bytes or above 4 MiB SHALL end the
connection, and `closed` SHALL return `Error::Airplay(TooLarge)` with that size.

#### Scenario: A size of 5 MiB
- **WHEN** the device sends a data stream header with a size of 5 MiB
- **THEN** the connection closes and `closed` returns `Error::Airplay(TooLarge(5242880))`

### Requirement: HTTP messages have size limits and can come in parts
The library SHALL read an HTTP or RTSP message from the device in any number of parts.
`http::Message::parse` SHALL leave the buffer unchanged while the message is not complete. A message
head above 16 KiB SHALL fail with `Error::Airplay(HeadTooLarge)`. A `Content-Length` above 1 MiB
SHALL fail with `Error::Airplay(TooLarge)`. Header names SHALL be compared without case. A written
request or response SHALL have a `Content-Length` header when its body is not empty.

#### Scenario: A head in one-byte parts
- **WHEN** the device sends a valid response one byte at a time
- **THEN** the library reads the same response as when it comes in one piece

### Requirement: AirPlay frames carry at most 1024 bytes
After pair verify, each AirPlay connection SHALL send its data in frames: a 2-byte little-endian
length, the encrypted data and a 16-byte tag, with the length as additional data. A sent frame
SHALL carry at most 1024 bytes of plain data (`BLOCK_LEN`); a received frame can have any 16-bit
length. The cipher and its counters are in `hap-pairing`.

#### Scenario: A long message
- **WHEN** the library sends a data stream message of 3000 bytes
- **THEN** the device receives it in three frames of 1024, 1024 and 952 bytes of plain data

### Requirement: Each AirPlay connection has its own keys
The keys of each AirPlay connection SHALL be made from the pair-verify secret with HKDF-SHA512, with
its own salt and key names. On the event connection, the client SHALL write with the `Read` key and
read with the `Write` key, the opposite of the control connection. The data stream salt SHALL end
with the seed of its SETUP in decimal. A seed above `i64::MAX` SHALL be sent in the SETUP as a
negative 8-byte plist integer, while the salt SHALL use its unsigned decimal form.

#### Scenario: The largest seed
- **WHEN** the data stream SETUP uses the seed `u64::MAX`
- **THEN** the SETUP holds the plist integer -1 and the salt ends with `18446744073709551615`

### Requirement: A test can act as the AirPlay device
`ratv_airplay::keys::Side::Device` SHALL give the keys of the device side, so that a test can act
as the device.

#### Scenario: A fake device reads a message
- **WHEN** a fake device makes its keys with `Side::Device` from the same pair-verify secret
- **THEN** it reads each encrypted message that the client sends

### Requirement: The AirPlay connections do no I/O
`ratv_airplay::Channel` and `ratv_airplay::DataStream` SHALL do no I/O: the caller SHALL pass the
received bytes in and write the bytes from `take_transmit` itself.

#### Scenario: Bytes in and out
- **WHEN** a caller puts a received message into the receive buffer of a channel
- **THEN** `poll_message` returns it, and the channel opened no socket

### Requirement: Feedback requests find a dead connection
The library SHALL send `POST /feedback` on the control connection every 2 s, with no burst after a
long write. When a feedback tick finds that the first feedback request sent after the last control
data is more than 10 s old, the connection SHALL close and `closed` SHALL return
`Error::NoAnswer("feedback")`. Control data that waits unread SHALL be read before this check.

#### Scenario: The device stops answering feedback
- **WHEN** the device stops sending data on the control connection
- **THEN** within about 14 s `closed` returns `Error::NoAnswer("feedback")`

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

### Requirement: All received messages go to a broadcast channel
`mrp::Client::messages` SHALL return a receiver of each MRP message that the task publishes after
the receiver was made. Messages that come with the device info during connect SHALL update the state
but SHALL NOT be published. The channel SHALL hold 64 messages; a receiver that reads too slowly
SHALL get `RecvError::Lagged`. Each message SHALL be published after the now playing and volume
values were updated from it, except the first now playing value, which waits as `mrp-now-playing`
says.

#### Scenario: A volume change
- **WHEN** the device sends `VOLUME_DID_CHANGE_MESSAGE`
- **THEN** a receiver gets the message, and `volume()` already has the new level when it does

### Requirement: A kept message keeps its read buffer
An `Envelope` SHALL share memory with the read buffer it came from, so each kept `Envelope` and each
unread message keeps that memory in use.

#### Scenario: A kept message
- **WHEN** a receiver keeps one `Envelope` from a read
- **THEN** the read buffer of that read stays in use until the `Envelope` is dropped

### Requirement: An invalid MRP header ends the connection
An MRP message in the data stream whose length prefix or `ProtocolMessage` header cannot be decoded
(a length past the end of the data, an unsupported wire type, a header string that is not UTF-8)
SHALL end the connection, and `closed` SHALL return `Error::Mrp` with the decode error.

#### Scenario: A truncated message
- **WHEN** the data stream holds an MRP message whose length prefix is larger than the data
- **THEN** the connection closes and `closed` returns `Error::Mrp(Truncated)`

### Requirement: An invalid MRP payload does not end the connection
A message with a valid header and a payload that cannot be decoded SHALL NOT change the now playing
or volume state. When it is a now playing or volume message, the library SHALL log it at `debug`.
The library SHALL still publish the message to `messages` and keep the connection open. During
connect, a device info payload that cannot be decoded SHALL fail `connect`.

#### Scenario: A now playing message with an invalid payload
- **WHEN** the device sends a `SET_STATE_MESSAGE` with a valid header and a payload that is not valid protobuf
- **THEN** the library logs it at `debug`, the now playing value does not change, and the connection stays open

### Requirement: The device info of the connect stays readable
`mrp::Client::device_info` SHALL return the device info that the device sent during connect,
including fields 59 (`airPlayServerConnectionInfo`), 60 (`airPlayBidirectionalAudioSessionID`)
and 61 (`homeKitUserIdentifiers`) that tvOS 27.3 sends.

#### Scenario: A device on tvOS 27.3
- **WHEN** the device info holds fields 59, 60 and 61
- **THEN** `device_info()` returns them in the matching fields

### Requirement: Every MRP message type is a typed payload
Each message of the `proto` module that is a payload of `ProtocolMessage` SHALL implement `Payload`
with its field number and its message type, so it can be sent with `request` or `send` and read with
`Envelope::payload`. `Envelope::decode` SHALL NOT copy: header strings and the payload SHALL be
slices of the input. `ratv_mrp::frames` SHALL split length-prefixed messages and stop after the
first error.

#### Scenario: Decode an answer
- **WHEN** a caller gets an `Envelope` that holds a `SetStateMessage`
- **THEN** `envelope.payload::<proto::SetStateMessage>()` returns it, and asking for another type fails with `UnexpectedPayload`

### Requirement: An IPv6 zone is kept for all connections
When the AirPlay address is an IPv6 address with a zone (scope id), the event and data connections
SHALL use the same zone. The session URL of RTSP requests SHALL put an IPv6 address in brackets.

#### Scenario: A link-local address
- **WHEN** `connect` is called with `[fe80::1%4]:7000`
- **THEN** the event and data connections also go to `fe80::1` with zone 4

### Requirement: The MRP text input message
`ratv_mrp::messages::text_input` SHALL build a `TextInputMessage` with the text and the action. The
`ratv` crate does not use it, and it is not tested on a device.

#### Scenario: Set a text
- **WHEN** a caller builds `text_input("abc", Set)`
- **THEN** the message holds the text `abc` and the action `Set`

### Requirement: MRP messages over 4 MiB are refused
`mrp::Client::send` and `mrp::Client::request` SHALL refuse a message that is larger than 4 MiB
after encoding, with `Error::InvalidArgument(Argument::MessageSize)`. The message SHALL NOT be
written to the outbox, no answer SHALL be waited for, and the connection SHALL stay open. The
background task SHALL NOT panic because of the size of a message from a caller.

#### Scenario: A message that is too large
- **WHEN** a caller sends an MRP message that is 4 MiB plus a few bytes after encoding
- **THEN** the call fails with `Error::InvalidArgument(Argument::MessageSize)`, `is_too_large` and `is_not_sent` are true, and the next request gets its answer

### Requirement: try_encode writes a message only up to a size
`ratv_mrp::try_encode` SHALL write nothing and return the length of the message with its length
prefix when that length is over `max`. Otherwise it SHALL write the same bytes as
`ratv_mrp::encode`.

#### Scenario: One byte over the limit
- **WHEN** `try_encode` is called with `max` one byte below the length of the message with its prefix
- **THEN** it returns that length and the buffer is unchanged

#### Scenario: At the limit
- **WHEN** `try_encode` is called with `max` equal to that length
- **THEN** it writes the same bytes as `encode`

### Requirement: Data stream sequence numbers start at a random number
For each connection, the first `sync` message that the library sends on the data stream SHALL have
a random sequence number. Each further `sync` message SHALL have the number of the one before plus
one. `DataStream::new` SHALL use the first number that it is given.

#### Scenario: The first sync messages
- **WHEN** a data stream made with the first number 4294967301 sends two `sync` messages
- **THEN** they have the sequence numbers 4294967301 and 4294967302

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

### Requirement: Connect answers a password challenge
When the device answers the first SETUP of a connect try with status 401 and a `WWW-Authenticate`
header with the scheme `Digest`, a realm, a nonce, no `qop`, no `opaque` and no algorithm other
than `MD5`, and `ClientOptions::airplay_password` is set, the library SHALL send that SETUP once
more, with the next CSeq, the same body and an `Authorization` header, at most once per connect
try. Such an answer of the device is a password challenge.

#### Scenario: Password set and accepted
- **WHEN** the device asks for a password, the option holds the right password and the caller calls `connect`
- **THEN** the library sends the first SETUP twice, the second time with `Authorization`, and the connect ends with open control, event and data connections

#### Scenario: No challenge
- **WHEN** the option is set and the device answers the first SETUP with status 200
- **THEN** no request of the connection has an `Authorization` header

#### Scenario: AppleTv connects MRP later
- **WHEN** a handle has Companion only because the device asked for a password, and the caller calls `connect_missing` with the right password in the options
- **THEN** MRP connects

### Requirement: Requests after an answered challenge carry the Digest answer
After the library answered a password challenge, every later request on the control connection
SHALL carry the header
`Authorization: Digest username="AirPlay", realm="<realm>", nonce="<nonce>", uri="<uri>", response="<hex>"`,
with the realm and the nonce of the challenge and the URI of the request. The response SHALL be
`MD5(MD5(user:realm:password):nonce:MD5(method:uri))`, with each MD5 as 32 lower-case hex
characters.

#### Scenario: Later requests
- **WHEN** the connect answered a challenge and the library sends RECORD, the data stream SETUP, a feedback request or TEARDOWN
- **THEN** each of these requests has an `Authorization` header with a response for its own method and URI

#### Scenario: Known values
- **WHEN** the realm is `airplay`, the nonce is `abc123`, the password is `secret` and the library sends a feedback request
- **THEN** the header is `Authorization: Digest username="AirPlay", realm="airplay", nonce="abc123", uri="/feedback", response="1f7606b1c14627a67991ec0ceb336c71"`

### Requirement: A password challenge without a usable password fails the connect
When the device answers the first SETUP with a password challenge and the option is not set, the
connect SHALL fail with `Error::Airplay(PasswordRequired)`. When the device answers a request of
the connect that carried an `Authorization` header with status 401, the connect SHALL fail with
`Error::Airplay(PasswordRejected)`. In both cases the library SHALL send TEARDOWN and close the
connections as for every failed step after pair-verify.

#### Scenario: No password set
- **WHEN** the device asks for a password and the option is `None`
- **THEN** `connect` fails with `Error::Airplay(PasswordRequired)`, no SETUP is sent a second time, and TEARDOWN is sent without an `Authorization` header

#### Scenario: Wrong password
- **WHEN** the device asks for a password, the option holds a wrong password and the device answers the second SETUP with status 401
- **THEN** `connect` fails with `Error::Airplay(PasswordRejected)`, no third SETUP is sent, and TEARDOWN is sent

#### Scenario: RECORD is refused after the answer
- **WHEN** the device accepts the second SETUP and answers RECORD with status 401
- **THEN** `connect` fails with `Error::Airplay(PasswordRejected)` and TEARDOWN is sent

#### Scenario: AppleTv with Companion
- **WHEN** `AppleTv::connect` runs with both protocols, the device asks for a password and the option is `None`
- **THEN** the handle is connected with Companion only, and `connect_error` for MRP gives `Error::Airplay(PasswordRequired)`

### Requirement: A locked password check fails the connect
When the device answers a request of the connect that carried an `Authorization` header with
status 453, the connect SHALL fail with `Error::Airplay(PasswordLocked)`. The library SHALL send
TEARDOWN and close the connections as for every failed step after pair-verify, and SHALL NOT
send the request again.

#### Scenario: Second SETUP gets status 453
- **WHEN** the device asks for a password, the option holds a password and the device answers the second SETUP with status 453
- **THEN** `connect` fails with `Error::Airplay(PasswordLocked)`, no third SETUP is sent, and TEARDOWN is sent

#### Scenario: RECORD gets status 453 after the answer
- **WHEN** the device accepts the second SETUP and answers RECORD with status 453
- **THEN** `connect` fails with `Error::Airplay(PasswordLocked)` and TEARDOWN is sent

#### Scenario: Status 453 with no challenge
- **WHEN** the device sends no password challenge and answers RECORD with status 453
- **THEN** `connect` fails with `Error::Airplay(Status(453))`

#### Scenario: AppleTv with Companion
- **WHEN** `AppleTv::connect` runs with both protocols and the MRP connect fails with `Error::Airplay(PasswordLocked)`
- **THEN** the handle is connected with Companion only, and `connect_error` for MRP gives `Error::Airplay(PasswordLocked)`

### Requirement: An empty pair-verify answer fails the connect
When the device answers pair-verify M1 with status 200 and an empty body, the connect SHALL fail
with `Error::Airplay(AccessDenied)`. The library SHALL send no pair-verify M3 and SHALL close the
connection as for every failed pair-verify. An answer with a body SHALL be handled as pair-verify
M2.

#### Scenario: Empty answer
- **WHEN** the device answers pair-verify M1 with status 200 and no body
- **THEN** `connect` fails with `Error::Airplay(AccessDenied)`, and no pair-verify M3 and no SETUP are sent

#### Scenario: Answer with a body that has no state
- **WHEN** the device answers pair-verify M1 with status 200 and a body that is not a pair-verify M2
- **THEN** `connect` fails with the pairing error of that body, not with `AccessDenied`

#### Scenario: Error status
- **WHEN** the device answers pair-verify M1 with status 403 and no body
- **THEN** `connect` fails with `Error::Airplay(Status(403))`

#### Scenario: AppleTv with Companion
- **WHEN** `AppleTv::connect` runs with both protocols and the MRP connect fails with `Error::Airplay(AccessDenied)`
- **THEN** the handle is connected with Companion only, and `connect_error` for MRP gives `Error::Airplay(AccessDenied)`
