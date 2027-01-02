# error-model Specification

## Purpose

Gives callers typed errors and helper checks, so that they can decide what to do with an error
without matching its text: try again, connect again, scan again, pair again, or give up. The
artwork error when no app plays is in `artwork`.

## Requirements

### Requirement: Each kind of failure has its own error variant
The library SHALL report each kind of failure as its own variant of `ratv::Error`, with typed
values where a caller needs them: `InvalidArgument` holds an `Argument`, `NotConnected` holds a
`Protocol`, and `NotListed` holds the MRP command. `Error` SHALL be `#[non_exhaustive]`. Errors of
the protocol crates SHALL be wrapped in their own variant and show their own text. Which variants
exist with which feature is specified in `build-features-and-platforms`.

#### Scenario: Match an argument
- **WHEN** a call fails because a value is not valid
- **THEN** the error is `Error::InvalidArgument` with the `Argument` of that value, and a caller can match it without its text

### Requirement: Wrapped errors keep the error of the protocol crate
`Error::Io` SHALL hold a network error, `Error::Hap` a pairing or encryption error,
`Error::Companion` a Companion protocol error, `Error::Airplay` an AirPlay transport error, and
`Error::Mrp` an MRP error. Each SHALL show the text of the error it holds.

#### Scenario: Refused connect
- **WHEN** the TCP connect is refused
- **THEN** the error is `Error::Io` with the kind `ConnectionRefused`

### Requirement: Errors of a request that was not sent
`Error::Closed` SHALL mean that the connection was closed before the message was queued or taken
from the outbox. `Error::SendTimeout` SHALL mean that the request was not written to the network
in time and was removed. `Error::QueueFull` SHALL mean that too much data waits to be sent
because the device does not read. In all three the message SHALL NOT have been sent, and earlier
messages of the same call may have been sent.

#### Scenario: Full outbox
- **WHEN** a call fails with `Error::QueueFull`
- **THEN** its message was not sent

### Requirement: Errors of a request that may have arrived
`Error::Disconnected` SHALL mean that the connection closed while a call or a connect step
waited; the request may have been sent. `Error::NoAnswer` SHALL name a request that the device
did not answer in time. `Error::Timeout` SHALL mean that connecting, a handshake step or a write
did not finish in time. As the reason from `closed`, `Disconnected` SHALL mean that the device
closed the connection, and `NoAnswer` that the device stopped answering Companion requests or MRP
feedback.

#### Scenario: Device closes the connection
- **WHEN** the device closes the connection while a request waits for its answer
- **THEN** the request fails with `Error::Disconnected`

### Requirement: Errors from the device or the app
`Error::CommandFailed` SHALL mean that the device did not run an MRP command, with the
`SendError` value in `send_error` and the `HandlerReturnStatus` value in `handler_status`.
`Error::NotListed` SHALL mean that the app does not list the command or the value of the call;
nothing SHALL have been sent. The calls that give it are in `playback-control`. `Error::Protocol`
SHALL mean that the device sent something unexpected.

#### Scenario: Command that the app does not list
- **WHEN** a call fails with `Error::NotListed`
- **THEN** its message was not sent

### Requirement: Errors of a call that cannot run now
`Error::NotConnected` SHALL mean that the handle has no client of the protocol this call needs;
when a call gives it and when `Error::Closed` is in `apple-tv-handle`. `Error::NoEndpoints` SHALL
mean that no address to connect to was given. `Error::NoTextField` SHALL mean that no text field
has focus. `Error::VolumeNotAvailable` SHALL mean that the device cannot change the volume, for
example with HDMI audio without CEC. `Error::NoChapter` SHALL mean that the item has no next or
previous chapter.

#### Scenario: No chapter
- **WHEN** a call fails with `Error::NoChapter`
- **THEN** its message was not sent and the item has no chapter in that direction

### Requirement: Siri errors
`Error::SiriActive` SHALL mean that another Siri session is active, `Error::SiriDisabled` that
Siri is off in the device settings, `Error::SiriNotRecording` that the device did not start
recording voice input, maybe because Siri is off, `Error::SiriNoAudio` that Siri was released
without audio, and `Error::SiriAsleep` that Siri was not started because the device is asleep.

#### Scenario: Siri is off
- **WHEN** a call fails with `Error::SiriDisabled`
- **THEN** `is_transient` is false

#### Scenario: Device asleep
- **WHEN** a call fails with `Error::SiriAsleep`
- **THEN** `is_transient` is false and `is_not_sent` is false

### Requirement: InvalidArgument covers every value that is not valid
`Error::InvalidArgument` SHALL mean that a value is outside its range, an option of a connect or
pairing call is not valid, a PIN is not only digits, a pairing password or the AirPlay password
of the connect options is empty, text is not a MAC address, or an MRP message is over 4 MiB.

#### Scenario: Value that is not valid
- **WHEN** a call fails with `Error::InvalidArgument`
- **THEN** nothing was sent and `is_transient` is false

### Requirement: Argument names the value that is not valid
`Error::InvalidArgument` SHALL name the argument with one `Argument` value: `Volume`, `Position`,
`Seconds`, `Rate`, `Rating`, `PacketSize`, `Timeout`, `ConnectTimeout`, `StallTimeout`,
`WriteTimeout`, `Name`, `MacAddress`, `Pin`, `Password`, `MessageSize`, `Songs` or `StartIndex`.
The error text SHALL be `invalid ` followed by `Argument::as_str`, which is lowercase except for
`MAC` and `PIN`. `Argument` SHALL be `#[non_exhaustive]`.

#### Scenario: Packet size text
- **WHEN** a Siri packet is too large
- **THEN** the error is `Error::InvalidArgument(Argument::PacketSize)` with the text `invalid packet size`

#### Scenario: PIN text
- **WHEN** a PIN has a letter
- **THEN** the error text is `invalid PIN`

#### Scenario: Password text
- **WHEN** a pairing password is empty
- **THEN** the error text is `invalid password`

#### Scenario: Songs text
- **WHEN** a song list is empty
- **THEN** the error text is `invalid songs`

#### Scenario: Start index text
- **WHEN** a start index is not in the song list
- **THEN** the error text is `invalid start index`

### Requirement: Protocol has a display name
`Protocol` SHALL display as `Companion` or `MRP`. The text of `Error::NotConnected` SHALL be the
protocol name followed by ` is not connected`.

#### Scenario: NotConnected text
- **WHEN** `Error::NotConnected(Protocol::Mrp)` is shown with `Display`
- **THEN** the text is `MRP is not connected`

### Requirement: root_cause looks through pairing steps
`Error::root_cause` SHALL return the cause of a failed pairing step, also of nested steps, and
`self` for every other error. It SHALL NOT follow `source()` of other errors. The checks
`is_closed`, `is_refused`, `is_network_down`, `is_timeout`, `is_not_reading`, `is_transient`,
`is_auth` and `is_other_device` SHALL give the answer of the root cause.

#### Scenario: Nested pairing step
- **WHEN** a pairing step fails with a pairing step that failed with `Error::Disconnected`
- **THEN** `root_cause` returns the inner `Error::Disconnected` and `is_closed` is true

### Requirement: Pairing step errors name the step and skipped frames
`Error::PairingStep` SHALL name the pairing reply that was awaited, for example `pair-setup M2`,
and list the type and payload length of the first frames skipped while waiting, up to 8 frames.
A network error SHALL be `Error::Io`, not a pairing step. Its text SHALL be the step, `: `, the
cause, and, when frames were skipped, ` (skipped frames: type T, N bytes)` with entries split by
`; `. The pairing protocol itself is specified in `hap-pairing`.

#### Scenario: Step with a skipped frame
- **WHEN** pair-verify M2 fails with a timeout after one frame of type 8 and 10 bytes was skipped
- **THEN** the text is `pair-verify M2: timed out (skipped frames: type 8, 10 bytes)`

#### Scenario: Many skipped frames
- **WHEN** a pairing step fails after 10 frames of other types were skipped
- **THEN** the error lists only the first 8 of them

### Requirement: is_closed tells that the connection is closed
`Error::is_closed` SHALL be true for `Error::Closed` and `Error::Disconnected`, also as the cause
of a failed pairing step, and false for every other error. A caller should use it for the error
of a call, not for the reason from `closed`, and should connect again. With `AppleTv`, a caller
should use `connect_missing` (see `apple-tv-handle`).

#### Scenario: Timeout is not closed
- **WHEN** a call fails with `Error::NoAnswer`
- **THEN** `is_closed` is false

### Requirement: is_refused tells that the port refused the connection
`Error::is_refused` SHALL be true for a network error of kind `ConnectionRefused`, also as the
cause of a failed pairing step, and false for every other error. The service may listen on
another port then, so a caller should scan again. Other connect errors, for example
`Error::Timeout`, can mean that the device is still starting.

#### Scenario: Refused connect
- **WHEN** a connect fails because the port refused it
- **THEN** `is_refused` is true

### Requirement: is_network_down tells that the network or the host is down
`Error::is_network_down` SHALL be true for a network error of kind `NetworkUnreachable`,
`HostUnreachable` or `NetworkDown`, and for the system code of "host is down" (`EHOSTDOWN`, 64 on
Apple and BSD systems, 112 on most Linux targets, `WSAEHOSTDOWN` 10064 on Windows), also as the
cause of a failed pairing step. This is common right after the host starts or changes its network
setup, and on macOS when the device sleeps. A caller should connect again later.

#### Scenario: Host down on macOS
- **WHEN** a connect fails with the raw system code 64 on macOS
- **THEN** `is_network_down` and `is_transient` are true

#### Scenario: Another code
- **WHEN** a connect fails with the raw system code 63 on macOS
- **THEN** `is_network_down` is false

### Requirement: is_timeout tells that something did not finish in time
`Error::is_timeout` SHALL be true for `Error::Timeout`, `Error::NoAnswer`, `Error::SendTimeout`
and a network error of kind `TimedOut`, also as the cause of a failed pairing step. The device
may then be busy, asleep or gone. It SHALL be false for `Error::QueueFull`, which also means that
the device does not read.

#### Scenario: Full outbox
- **WHEN** a call fails with `Error::QueueFull`
- **THEN** `is_timeout` is false

### Requirement: is_not_reading tells that the device does not read
`Error::is_not_reading` SHALL be true for `Error::SendTimeout` and `Error::QueueFull`, also as the
cause of a failed pairing step. The connection can still be open then. It SHALL be false for
`Error::Timeout`, which a write that reaches its limit gives (see `connection-lifecycle`).

#### Scenario: Write limit
- **WHEN** the connection closed with `Error::Timeout` because a write hit `write_timeout`
- **THEN** `is_not_reading` is false

### Requirement: is_transient tells that the same call can work later
`Error::is_transient` SHALL be true when `is_closed`, `is_timeout`, `is_network_down` or
`is_refused` is true; for `QueueFull`, `SiriActive` and `NotConnected`; for network errors of kind
`ConnectionReset`, `ConnectionAborted`, `BrokenPipe`, `UnexpectedEof`, `NotConnected` and
`AddrNotAvailable`; for the pairing device errors `Busy`, `Unavailable` and `Backoff`; and for a
pairing step whose cause is transient.

#### Scenario: Device busy with another pairing
- **WHEN** pairing fails with the device error `Busy`
- **THEN** `is_transient` is true

### Requirement: A transient error can need a step before the next try
A transient error SHALL NOT mean that the next try works without a step first. After a closed
connection, a caller should connect again before the next try. After a refused connect, a caller
should scan again first, because the service may use another port. After `NotConnected`, a
caller should call `AppleTv::connect_missing` first.

#### Scenario: Closed connection
- **WHEN** a call fails with `Error::Closed`
- **THEN** `is_transient` is true, and the same call on the same client fails again until the caller connects again

### Requirement: is_transient is false for errors that need a change first
`Error::is_transient` SHALL be false for every error not named as transient, for example
`InvalidArgument`, `NoEndpoints`, `NotListed`, `NoTextField`, `SiriDisabled`, `SiriNotRecording`,
`SiriNoAudio`, `VolumeNotAvailable`, `NoChapter`, `Protocol`, an error answer from the device,
rejected credentials, and the pairing device errors `MaxTries`, `MaxPeers` and `Unknown`.

#### Scenario: Error answer
- **WHEN** a command fails with `Error::CommandFailed`
- **THEN** `is_transient` is false

#### Scenario: Wrong PIN
- **WHEN** pairing fails with the device error `Authentication`
- **THEN** `is_transient` is false

### Requirement: is_auth tells that the credentials or the PIN were rejected
`Error::is_auth` SHALL be true for a bad signature, a bad SRP proof and the pairing device error
`Authentication`, inside `Error::Hap`, the Companion error or the AirPlay error, also as the cause
of a failed pairing step. It SHALL be false for a device with another identifier. After a
failed connect, a caller should pair again.

#### Scenario: Bad proof over AirPlay
- **WHEN** MRP pairing fails because the device proof does not match
- **THEN** `is_auth` is true

### Requirement: is_other_device tells that another device answered
`Error::is_other_device` SHALL be true when pair-verify finds a device identifier that differs
from the one in the credentials, also as the cause of a failed pairing step. The identifier SHALL
be checked before the signature, so for such a device `is_auth` SHALL be false. Usually another
device now has the address, so a caller should scan again; pairing again with this address pairs
the other device.

#### Scenario: Address now used by another device
- **WHEN** pair-verify finds another device identifier
- **THEN** `is_other_device` is true and `is_auth` is false

### Requirement: is_rejected tells that the device answered with an error
`Error::is_rejected` SHALL be true for a Companion device error answer, an MRP device error, an
MRP command that failed (`Error::CommandFailed`), and an AirPlay error status or password
error. So Companion connect gives it when the device rejects the system info or session start
request, and MRP connect and pairing give it when the device answers an RTSP request with an
error status. It SHALL be false for every other error, also other pairing errors. It SHALL NOT
look through pairing steps.

#### Scenario: App without a handler
- **WHEN** an MRP command fails with handler status 404
- **THEN** `is_rejected` is true

#### Scenario: Password required
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordRequired)`
- **THEN** `is_rejected` is true

### Requirement: is_too_large tells that a Companion message was too large
`Error::is_too_large` SHALL be true for a Companion frame that is larger than the frame
limit. From a call on an open connection it is our message, for example a very long text or URL;
`companion-connection` says what is sent then. From `closed` and from Companion connect after pair
verify it is a frame from the device. From Companion pairing it is a name, model or client id that
is too long, and the pairing ends.

#### Scenario: Very long text
- **WHEN** `set_text` is called with text that makes the frame too large
- **THEN** the call fails with an error where `is_too_large` and `is_not_sent` are true

### Requirement: is_not_sent tells that a request was not sent
`Error::is_not_sent` SHALL be true for `Closed`, `SendTimeout`, `QueueFull`, `NoEndpoints`,
`InvalidArgument`, `VolumeNotAvailable`, `NoChapter`, `NoTextField`, `CaptionsUnknown`,
`SiriActive`, `SiriDisabled`, `NotListed`, `NotConnected` and a Companion frame that is too
large. It SHALL be false for every other error, for example `Disconnected`, `NoAnswer` and
`Timeout`; false does not mean that the device got the request.

#### Scenario: Not sent in time
- **WHEN** a request fails with `Error::SendTimeout`
- **THEN** `is_not_sent` is true and it is safe to send the request again

#### Scenario: Connection closed while waiting
- **WHEN** a request fails with `Error::Disconnected`
- **THEN** `is_not_sent` is false

#### Scenario: Caption state not known
- **WHEN** `toggle_captions` fails with `Error::CaptionsUnknown`
- **THEN** `is_not_sent` is true

### Requirement: is_not_sent is for the errors of calls
Of the connect errors, `NoEndpoints` and `InvalidArgument` SHALL give `Error::is_not_sent` true.
Other connect errors can also give true, for example `Closed` or a too-large frame from the device,
so a caller should rely on it only for those two. A caller should not use it for the reason from
`closed`.

#### Scenario: Connect timeout
- **WHEN** a connect fails with `Error::Timeout`
- **THEN** `is_not_sent` is false

### Requirement: is_not_sent covers only the failing message
A call that sends more than one message can fail after it sent some of them; then
`Error::is_not_sent` SHALL tell only about the failing message. Examples are `hold`,
play and pause when they try another command or protocol, and a Companion text call that sent
`_tiStart` (see `device-services`) and then fails with `NoTextField`: it SHALL have sent no
`_tiC` event. `press`, `double_tap` and the releases are in `keys-and-touch` and
`siri-voice-input`.

#### Scenario: Text call without a text field
- **WHEN** the text session is started, no text field has focus, and `set_text` fails with `Error::NoTextField`
- **THEN** `is_not_sent` is true, and no message was sent for the call

#### Scenario: Text call that started the text session
- **WHEN** the `_tiStart` of the connect got no answer, no text field has focus, and the caller calls `set_text("abc")`
- **THEN** the call sends `_tiStart`, sends no `_tiC`, and fails with `Error::NoTextField`, for which `is_not_sent` is true

### Requirement: mrp_device_code gives the code of an MRP device error
`Error::mrp_device_code` SHALL return the code of an MRP device error as `i32`, also a code that
the `ErrorCodes` enum does not have, and `None` for every other error, also for
`Error::CommandFailed`. `ErrorCodes` SHALL be reachable as `ratv::mrp::ErrorCodes`.

#### Scenario: Device error code
- **WHEN** an MRP request fails with an MRP device error with code 35
- **THEN** `mrp_device_code` returns `Some(35)`, and `is_rejected` is true

### Requirement: Pairing errors name the failure
`ratv_hap::Error` SHALL have one variant for each failure: `Tlv` for a message that is not valid
TLV8, `Device` for a device error (see `hap-pairing`), `UnexpectedState` for a wrong
pairing state with the expected and the received state, `MissingField` for a missing TLV item,
`InvalidLength` for a TLV item with the wrong length, `InvalidSrpParameters`, `BadProof` for a
device SRP proof that does not match, usually after a wrong PIN, and `BadSignature` for a failed
signature check.

#### Scenario: Wrong pairing state
- **WHEN** the device sends state 4 where state 2 was expected
- **THEN** the error is `UnexpectedState { expected: 2, got: Some(4) }`

### Requirement: Pairing errors for keys and decryption
`ratv_hap::Error` SHALL have `InvalidPublicKey` for a public key that is not a valid curve point or
a pair-verify key that gives no shared secret, `UnknownAccessory` for a device identifier that does
not match the credentials, and `Decrypt` when authenticated decryption fails. `DeviceError::code`
SHALL give the TLV error code of a device error.

#### Scenario: Code of a device error
- **WHEN** a caller calls `code()` on `DeviceError::Busy`
- **THEN** it returns 7

### Requirement: Companion errors name the failure
`ratv_companion::Error` SHALL have one variant for each failure: `FrameTooLarge` for a frame over
the limit, `FrameTooShort` for an encrypted frame with a payload that is shorter than the tag,
`Opack` for a payload that is not valid OPACK, `Hap` for a pairing or decryption error,
`PairingReply` for a pairing reply that could not be decoded, with the frame type, the payload
length and the first 64 bytes, `InvalidField` for a missing or wrong field, and `Device` for an
error answer.

#### Scenario: Error answer
- **WHEN** the device answers a request with `_ec`, `_ed` and `_em`
- **THEN** the error is `Device` with the code, the domain and the message

### Requirement: MRP errors name the failure
`ratv_mrp::Error` SHALL have one variant for each failure: `Decode` for protobuf data that is not
valid, `Truncated` for a length or field past the end of the data, `WireType` for groups, which
MRP does not use, `Utf8` for a header string that is not UTF-8, `UnexpectedPayload` for another
payload than the one requested, `Encode` for a failed Opus encoding, and `Device` for an error
code from the device, usually an `ErrorCodes` value, with a text that may be empty.

#### Scenario: Group wire type
- **WHEN** an MRP envelope has a field with the group wire type 3
- **THEN** decoding fails with `WireType(3)`

### Requirement: AirPlay errors name the failure
`ratv_airplay::Error` SHALL have one variant for each failure: `InvalidMessage` for a malformed
HTTP or RTSP message, `HeadTooLarge` for a message head over `http::MAX_HEAD_LEN`, `TooLarge` for
a body or data stream message size outside the allowed range, `Hap` for a decryption error,
`Plist` for a binary plist that is not valid, `Status` for an error status from the device, and
`MissingField` for a field that a response lacks.

#### Scenario: Error status
- **WHEN** the device answers pair-setup M3 with status 403
- **THEN** the error is `Status(403)`

### Requirement: TLV8 and OPACK errors name the failure
`ratv_codec::tlv8::Error::Truncated` SHALL give the offset of a cut off item. `opack::Error` SHALL
name an early end, an unknown tag, a reference past the object table, a string that is not UTF-8,
an integer over 64 bits, nesting deeper than `MAX_DEPTH`, and bytes after the top value.

#### Scenario: Bytes after the value
- **WHEN** OPACK data has 2 bytes after the top value
- **THEN** decoding fails with `TrailingBytes(2)`

### Requirement: Binary plist errors name the failure
`ratv_codec::bplist::Error` SHALL name a bad header, trailer, marker, key or string, an early end,
a reference outside the offset table, an integer that does not fit in an `i64`, nesting deeper than
`MAX_DEPTH`, more than `MAX_VALUES` values, and strings over their byte limit.

#### Scenario: Not a binary plist
- **WHEN** the data does not start with `bplist0`
- **THEN** decoding fails with `InvalidHeader`

### Requirement: Protocol crate errors can be compared and cloned
The errors of `ratv-hap`, `ratv-companion` and `ratv-mrp`, and the TLV8, OPACK and binary plist
errors of `ratv-codec`, SHALL implement `Clone`, `PartialEq` and `Eq`. Each SHALL be
`#[non_exhaustive]`.

#### Scenario: Compare MRP errors
- **WHEN** a caller compares two `ratv_mrp::Error::Truncated` values
- **THEN** they are equal, and a clone of one is equal to it

### Requirement: is_too_large tells that an MRP message was too large
`Error::is_too_large` SHALL also be true for `Error::InvalidArgument(Argument::MessageSize)`: an
MRP message from a caller that is larger than 4 MiB after encoding.

#### Scenario: Very large MRP message
- **WHEN** `mrp::Client::send` is called with a message over 4 MiB after encoding
- **THEN** the call fails with an error where `is_too_large` and `is_not_sent` are true

### Requirement: TaskPanicked names a panic of the background task
`Error::TaskPanicked` SHALL be the reason from `closed` when the background task of a connection
panicked. It is a bug in the library. `is_transient` and `is_not_sent` SHALL be false for it.

#### Scenario: Reason after a panic
- **WHEN** the background task panics
- **THEN** `closed` returns `Error::TaskPanicked`, and `is_transient` is false

### Requirement: is_not_sent after a launch that fell back
When `launch_app` sent `LaunchApp`, got the missing handler error and then fails at
`_launchApp`, `Error::is_not_sent` SHALL tell only about `_launchApp`: true means that
`_launchApp` was not sent, and `LaunchApp` was sent in each case.

#### Scenario: The legacy launch request is not sent
- **WHEN** the device answered `LaunchApp` with `_ec` 58822 and `_launchApp` is refused because the outbox is full
- **THEN** `launch_app` fails with `Error::QueueFull`, `is_not_sent` is true, and the device got `LaunchApp` and no `_launchApp`

### Requirement: CaptionsUnknown tells that the caption state is not known
`Error::CaptionsUnknown` SHALL mean that the device did not say whether captions are on, so
`toggle_captions` sent nothing. `is_transient` SHALL be false for it. The variant SHALL exist
with every feature set, as `NoTextField` does.

#### Scenario: No caption state
- **WHEN** a call fails with `Error::CaptionsUnknown`
- **THEN** its message was not sent, `is_not_sent` is true and `is_transient` is false

### Requirement: AirPlay password errors have their own variants
`ratv_airplay::Error` SHALL have the variant `PasswordRequired` for a password challenge during
connect when no password is set, and the variant `PasswordRejected` for a status 401 during
connect after an answer with the password. Neither SHALL be reported as `Status(401)`.

#### Scenario: Password challenge without a password
- **WHEN** the device answers the first SETUP with a password challenge and no password is set
- **THEN** the error is `PasswordRequired`

#### Scenario: Password not accepted
- **WHEN** the device answers a request of the connect that carried the password answer with status 401
- **THEN** the error is `PasswordRejected`

### Requirement: Helpers tell the AirPlay password errors apart
`Error::is_password_required` SHALL be true only for `Error::Airplay(PasswordRequired)`, and
`Error::is_password_rejected` only for `Error::Airplay(PasswordRejected)`. Both SHALL exist only
with the feature `mrp`. `Error::is_auth` and `Error::is_transient` SHALL be false for both
errors: pairing again or trying again does not help; the caller sets or corrects
`ClientOptions::airplay_password`.

#### Scenario: Password required
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordRequired)`
- **THEN** `is_password_required` is true, and `is_password_rejected`, `is_auth` and `is_transient` are false

#### Scenario: Other status
- **WHEN** an MRP connect fails with `Error::Airplay(Status(401))`
- **THEN** `is_password_required` and `is_password_rejected` are false

### Requirement: A locked AirPlay password check has its own variant
`ratv_airplay::Error` SHALL have the variant `PasswordLocked` for a status 453 during connect
after an answer with the password. It SHALL NOT be reported as `Status(453)`. A status 453 for a
request without the password answer SHALL stay `Status(453)`.

#### Scenario: Status 453 after the answer
- **WHEN** the device answers a request of the connect that carried the password answer with status 453
- **THEN** the error is `PasswordLocked`

#### Scenario: Status 453 without an answer
- **WHEN** the device sent no password challenge and answers RECORD with status 453
- **THEN** the error is `Status(453)`

### Requirement: A helper tells the locked AirPlay password check
`Error::is_password_locked` SHALL be true only for `Error::Airplay(PasswordLocked)`, and SHALL
exist only with the feature `mrp`. For this error `Error::is_rejected` SHALL be true, and
`Error::is_password_required`, `Error::is_password_rejected`, `Error::is_auth` and
`Error::is_transient` SHALL be false: the time of the lock is not known, and pairing again does
not help.

#### Scenario: Locked
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordLocked)`
- **THEN** `is_password_locked` and `is_rejected` are true, and `is_password_required`, `is_password_rejected`, `is_auth` and `is_transient` are false

#### Scenario: Other status
- **WHEN** an MRP connect fails with `Error::Airplay(Status(453))`
- **THEN** `is_password_locked` is false

#### Scenario: Wrong password
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordRejected)`
- **THEN** `is_password_locked` is false

### Requirement: A device that refuses clients outside the home has its own AirPlay variant
`ratv_airplay::Error` SHALL have the variant `AccessDenied` for a device that refuses the client
because "Allow Access" in its AirPlay settings is "Only People Sharing This Home". The error text
SHALL say that the device allows access only to people who share its home.

#### Scenario: Error text
- **WHEN** a call fails with `Error::Airplay(AccessDenied)`
- **THEN** the error text names the access limit and holds no status number

### Requirement: is_access_denied tells that the Allow Access setting refused the client
`Error::is_access_denied` SHALL be true for `Error::Airplay(AccessDenied)`, and for a Companion
pairing step that failed with the device error code 58760. It SHALL be false for every other
error. For these errors `Error::is_auth` and `Error::is_transient` SHALL be false: pairing again
or a new try does not help until the setting is changed on the device.

#### Scenario: MRP connect
- **WHEN** an MRP connect fails with `Error::Airplay(AccessDenied)`
- **THEN** `is_access_denied` is true, and `is_auth` and `is_transient` are false

#### Scenario: Companion pairing start
- **WHEN** a Companion pairing step fails with the device error code 58760
- **THEN** `is_access_denied` is true, and `is_auth`, `is_transient` and `is_rejected` are false

#### Scenario: Other device error in pairing
- **WHEN** a Companion pairing step fails with the device error code 58822
- **THEN** `is_access_denied` is false

#### Scenario: Other status
- **WHEN** a call fails with `Error::Airplay(Status(403))`
- **THEN** `is_access_denied` is false

#### Scenario: Password errors
- **WHEN** an MRP connect fails with `Error::Airplay(PasswordRequired)`
- **THEN** `is_access_denied` is false

### Requirement: is_rejected is true for the AirPlay access denied error
`Error::is_rejected` SHALL be true for `Error::Airplay(AccessDenied)`: the device got the request
and refused the client. This adds to the errors that the requirement "is_rejected tells that the
device answered with an error" names.

#### Scenario: Access denied
- **WHEN** an MRP connect fails with `Error::Airplay(AccessDenied)`
- **THEN** `is_rejected` is true
