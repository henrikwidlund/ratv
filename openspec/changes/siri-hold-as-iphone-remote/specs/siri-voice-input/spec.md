# Spec Delta

## ADDED Requirements

### Requirement: Companion holds the Siri key around the session
Companion `start_siri` SHALL first send `_hidC` 10 with `_hBtS` 0 and then `_hidC` 10 with
`_hBtS` 1, wait for both answers, and only then send `_siriStart`. The release SHALL be `_hidC` 10
with `_hBtS` 2 and then `_siriStop`.

#### Scenario: Start and finish
- **WHEN** a caller calls `start_siri`, sends audio and calls `finish`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 0, `_hidC` 10 with `_hBtS` 1, `_siriStart`, the audio, `_hidC` 10 with `_hBtS` 2 and `_siriStop`, in this order

### Requirement: The Siri key is released only after a press
When one of the two key messages of Companion `start_siri` fails, `start_siri` SHALL fail with
that error and SHALL NOT send `_siriStart` or `_siriStop`. When the press with `_hBtS` 1 was not
queued or was not sent, no key release SHALL be sent. When the press was sent or may have been
sent, the key release SHALL be queued.

#### Scenario: Key press refused
- **WHEN** the device answers the `_hidC` press of `start_siri` with an error
- **THEN** `start_siri` fails with that error, no `_siriStart` is sent, and the key release is queued

#### Scenario: Outbox full before the key
- **WHEN** the outbox is full and `start_siri` is called
- **THEN** `start_siri` fails with `Error::QueueFull` and no key release is sent

### Requirement: The Companion start does not wait for its answer
Companion `start_siri` SHALL return when `_siriStart` is queued, and SHALL fail when it cannot be
queued. When the device answers `_siriStart` with an error, or the answer does not come within
`ClientOptions::timeout` (`Error::NoAnswer`, or `Error::SendTimeout` when the message was not
sent), the next `send` or `push_pcm` SHALL fail with that error and SHALL NOT send its audio, and
`finish` SHALL release Siri without the rest of the audio and then fail with that error, unless
the release fails.

#### Scenario: Audio before the answer
- **WHEN** a caller sends 5 packets right after `start_siri` and the device has not answered `_siriStart`
- **THEN** the device gets the audio event without a wait for that answer

#### Scenario: Start refused
- **WHEN** the device answers `_siriStart` with an error and the caller then calls `send`
- **THEN** `send` fails with that device error and no audio is sent

#### Scenario: No answer to the start
- **WHEN** the device does not answer `_siriStart` within `timeout` and the caller then calls `finish`
- **THEN** the device gets the key release and `_siriStop`, and `finish` fails with `Error::NoAnswer`

### Requirement: Each Companion audio event carries a level
Each `_siA` event SHALL carry a level as a 32-bit float. For audio from `push_pcm`, the level
SHALL be the root mean square of the samples of the packets in the event, where 1.0 is full
scale; the silence that fills the last frame counts. For packets from `Siri::send`, the level
SHALL be the last value of `set_gain`, or 1.0.

#### Scenario: Silence from push_pcm
- **WHEN** a caller pushes 1600 samples of value 0 with `push_pcm`
- **THEN** the device gets one audio event with level 0.0

#### Scenario: Opus packets without set_gain
- **WHEN** a caller sends 5 packets with `send`
- **THEN** the device gets one audio event with level 1.0

### Requirement: set_gain gives the level for Opus packets
`companion::Siri::set_gain` SHALL set the level of the audio events that are sent after the call
from packets of `send`. A value below 0.0 SHALL count as 0.0, a value above 1.0 as 1.0, and NaN
as 1.0. `ratv::Siri::set_gain` SHALL pass the value on over Companion and do nothing over MRP.

#### Scenario: Level from the caller
- **WHEN** a caller calls `set_gain(0.25)` and then sends 5 packets with `send`
- **THEN** the device gets one audio event with level 0.25

### Requirement: No Siri session while the device is asleep
When the last attention state that the device reported over Companion is asleep, Companion
`start_siri` SHALL send `_hidC` 10 with `_hBtS` 0, then 1, then 2, SHALL NOT send `_siriStart`,
and SHALL fail with `Error::SiriAsleep`. The checks for a closed connection, Siri off and an
active Siri come first and send nothing. `AppleTv::start_siri` SHALL then not try MRP.

#### Scenario: Device asleep
- **WHEN** the device reported that it is asleep and `start_siri` is called
- **THEN** the device gets the three `_hidC` 10 messages and no `_siriStart`, and the call fails with `Error::SiriAsleep`

#### Scenario: State not known
- **WHEN** the device did not report an attention state and `start_siri` is called
- **THEN** the Siri session starts

### Requirement: A Menu key ends the Companion Siri session
When a Menu key down event is sent over a Companion connection while a `Siri` of that connection has
queued `_siriStart` and no `_siriStop`, the library SHALL send `_siriStop` before the key event,
skipping the outbox size limit, and `_siriStop` SHALL be sent only once for that session.
`Siri::ended` SHALL then be true, audio given after that SHALL NOT be sent and the call SHALL
return `Ok`, and `finish` SHALL send the key release.

#### Scenario: Menu while Siri is held
- **WHEN** a `Siri` over Companion exists and the caller presses Menu over the same connection
- **THEN** the device gets `_siriStop` and then the Menu key, and `ended` is true

#### Scenario: Finish after Menu
- **WHEN** Menu ended the session and the caller calls `finish`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and no `_siriStop`, and `finish` returns `Ok`

### Requirement: An endpoint does not end the Companion session
Over Companion, an endpoint from the device SHALL NOT end the session of a `Siri`, before or
after the first audio: `ended` SHALL NOT become true from an endpoint, audio given after the
endpoint SHALL be sent, and `finish` and the drop SHALL send the Siri key up and then
`_siriStop`. Over MRP, `ended` SHALL always be false.

#### Scenario: Audio after the endpoint
- **WHEN** the device sends an endpoint after audio was sent, and the caller sends 5 more packets and calls `finish`
- **THEN** `ended` is false, the device gets the 5 packets, `_hidC` 10 with `_hBtS` 2 and `_siriStop`, and `finish` returns `Ok`

#### Scenario: Endpoint before the first audio
- **WHEN** the device sends an endpoint before any audio of a `Siri` is sent
- **THEN** `ended` is false and the audio is sent

#### Scenario: Connection closed after an endpoint
- **WHEN** the device sent an endpoint, the connection is closed, and the caller calls `finish`
- **THEN** `finish` fails with `Error::Closed`

## MODIFIED Requirements

### Requirement: Companion start message
Companion `start_siri` SHALL send a `_siriStart` request with `_vtDurMs` 0.0 and `_vtTwoShotSec`
0.0 as 64-bit floats. `_siriStop` SHALL have the same content. With `SiriOptions::ptt_flags`,
which is off by default, the start and the stop SHALL also carry `_pttEligible` as boolean true,
and SHALL NOT carry `_isVT`. When the start was not sent, `finish` and the drop SHALL send no
`_siriStop`.

#### Scenario: Default options
- **WHEN** `start_siri` is called with `SiriOptions::default()`
- **THEN** the device gets `_siriStart` without `_isVT` and `_pttEligible`

#### Scenario: Push-to-talk flag
- **WHEN** `start_siri` is called with `ptt_flags` on
- **THEN** the device gets `_siriStart` with `_pttEligible` true and without `_isVT`

### Requirement: finish sends the rest and releases Siri
`Siri::finish` SHALL send the audio that is left and then release Siri: the Siri key up and then
`_siriStop` over Companion, the Siri button up over MRP. The release SHALL skip the outbox size
limit. When the outbox is full, `finish` SHALL fail with `Error::QueueFull`, the rest of the audio
SHALL NOT be sent, and Siri SHALL be released.

#### Scenario: Normal finish
- **WHEN** a caller sends audio and calls `finish`
- **THEN** the device gets the rest of the audio and then the release, and the device answers

### Requirement: A finish that fails still releases Siri
When `finish` fails before it sends the release, for example with `Error::SiriNotRecording` over
MRP or with a send error of the audio, Siri SHALL be released as when a `Siri` is dropped. Over
Companion, after a Menu key ended the session (see `ended`), no `_siriStop` SHALL be sent; the
Siri key up SHALL still be sent.

#### Scenario: MRP device does not record
- **WHEN** over MRP the device never reports recording and `finish` fails with `Error::SiriNotRecording`
- **THEN** the Siri button up is still queued, and the next `start_siri` on that connection works

### Requirement: A release that is not sent in time is sent later
When a message of the Companion release of `finish` fails with `Error::SendTimeout`, the library
SHALL queue that message again and send it later without a time limit, so the device does not
keep Siri held. The release messages after it SHALL still be sent. A message SHALL NOT be queued
again when the connection closes first. `_siriStop` SHALL NOT be sent when a Menu key ended the
session before (see `ended`).

#### Scenario: Device does not read
- **WHEN** the device stops reading and the release of `finish` fails with `Error::SendTimeout`
- **THEN** the release is sent once the device reads again

### Requirement: Dropping a Siri releases it
When a `Siri` is dropped without `finish`, or after a `finish` that failed before the release was
sent, the library SHALL queue the release, skipping the outbox size limit. It SHALL NOT queue a
message of the release that was already sent, the Siri key up when the key press was not sent, or
`_siriStop` when the start was not sent or a Menu key ended the session before (see `ended`). The
next `start_siri` on that connection SHALL then work.

#### Scenario: Dropped while held
- **WHEN** a caller drops a `Siri` after the start
- **THEN** the device gets the release

#### Scenario: Dropped after an endpoint
- **WHEN** the device sent an endpoint after audio was sent and the caller drops the `Siri`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and then `_siriStop`

#### Scenario: Dropped after a Menu key
- **WHEN** a Menu key ended the session and the caller drops the `Siri`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and no `_siriStop`

### Requirement: The device endpoint is answered
When the device sends the Companion `_siriEndpoint` request, the library SHALL answer it with the
error response of a request without a handler, as the iPhone remote has none: the same `_x`
(transaction id), `_rT` 0, `_ec` 58822, `_ed` "RPErrorDomain", an empty content, no `_em` and no
`_i`. The answer SHALL skip the outbox size limit. The library SHALL send `Event::SiriEndpoint`
to the receivers of `events()`.

#### Scenario: Endpoint request
- **WHEN** the device sends `_siriEndpoint`
- **THEN** it gets a response with the `_x` of its request, `_ec` 58822 and `_ed` "RPErrorDomain", and the receivers of `events()` get `Event::SiriEndpoint`

### Requirement: The docs give the guidance for a Siri answer over Companion
The documentation of `Siri::finish` SHALL tell callers to keep the Companion connection open
until Siri has answered, for example for 20 s after `finish`, and to call `finish` before the
device stops listening, because on tvOS 27.2.1 the Siri layer could stay on screen and block
navigation for some minutes. It SHALL name `Event::SiriEndpoint` as the sign that the device
stopped listening.

#### Scenario: Developer ends a Siri request
- **WHEN** a developer reads the docs of `Siri::finish`
- **THEN** the docs say to keep the connection open for about 20 s and to call `finish` before the device stops listening, and they name `Event::SiriEndpoint`

### Requirement: finish without audio fails with SiriNoAudio
When no audio was sent, `finish` SHALL still release Siri and then fail with
`Error::SiriNoAudio`, except over MRP after a send gave up (see "MRP finish keeps the
not-recording error of a send"). If the release fails, it SHALL fail with the error of the release.
Over Companion, a start error SHALL come before `Error::SiriNoAudio`, and when a Menu key ended
the session before (see `ended`), `finish` SHALL return `Ok` if the release works and there is no
start error.

#### Scenario: No audio given
- **WHEN** a caller calls `finish` without sending audio
- **THEN** the release is sent and `finish` fails with `Error::SiriNoAudio`

#### Scenario: Menu before the first audio
- **WHEN** over Companion a Menu key ended the session before audio was sent, and the caller calls `finish`
- **THEN** `finish` returns `Ok`

### Requirement: A closed connection gives Closed
`start_siri` on a closed connection SHALL fail with `Error::Closed`, not with an error from the
last value of the connection. `Siri::send` and `push_pcm` on a closed connection SHALL fail with
`Error::Closed`, also when the answer to the start has not come, unless a Menu key ended the
Companion session before (see `ended`). `Siri::finish` on a closed connection SHALL fail with
`Error::Closed`, unless a Menu key ended the Companion session before.

#### Scenario: Siri kept over a close
- **WHEN** a `Siri` exists, the connection is closed, and `send` is called
- **THEN** `send` fails with `Error::Closed`

#### Scenario: Finish after a close
- **WHEN** a `Siri` exists, no Menu key ended the session, the connection is closed, and `finish` is called
- **THEN** `finish` fails with `Error::Closed`

## REMOVED Requirements

### Requirement: The endpoint after audio ends the session
**Reason**: The iPhone remote has no handler for `_siriEndpoint` and sends audio until the release. The library does the same (design.md D9).
**Migration**: `Siri::ended` is true only after a Menu key. A caller that used it to see that the device stopped listening reads `Event::SiriEndpoint` from `events()`. See "An endpoint does not end the Companion session".

### Requirement: An endpoint before the first audio belongs to an earlier session
**Reason**: No endpoint ends a session, so a late endpoint of an earlier session needs no rule.
**Migration**: None. See "An endpoint does not end the Companion session".
