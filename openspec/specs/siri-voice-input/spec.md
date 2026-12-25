# siri-voice-input Specification

## Purpose

Lets a caller hold Siri, send recorded voice to it over Companion or MRP, and release it so that
the Apple TV answers, as the Siri button of a remote does.

## Requirements

### Requirement: Siri uses Companion first
`AppleTv::start_siri` SHALL use Companion when it is open, else MRP when it is open. When both
have closed, it SHALL use Companion and fail with `Error::Closed`. The returned `Siri` SHALL be
`Siri::Companion` or `Siri::Mrp` to show the protocol. A caller that wants to choose the protocol
should use `start_siri` of the protocol client.

#### Scenario: Both protocols open
- **WHEN** Companion and MRP are open and `start_siri` is called
- **THEN** it returns `Siri::Companion`

#### Scenario: No Companion
- **WHEN** the handle has only MRP and `start_siri` is called
- **THEN** it returns `Siri::Mrp`

### Requirement: Siri fails early when it is off
Companion `start_siri` SHALL fail with `Error::SiriDisabled` and send nothing when the device
reported that Siri is off in its settings. `AppleTv::start_siri` SHALL then not try MRP.

#### Scenario: Siri off
- **WHEN** the device reported Siri off and `start_siri` is called with Companion open
- **THEN** the call fails with `Error::SiriDisabled` and no Siri message is sent

### Requirement: One Siri at a time per connection
`start_siri` SHALL fail with `Error::SiriActive` while another `Siri` of the same protocol
connection exists. The next `start_siri` SHALL work once that `Siri` is finished or dropped.

#### Scenario: Second start
- **WHEN** a `Siri` over Companion exists and `start_siri` is called again over Companion
- **THEN** the call fails with `Error::SiriActive`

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

### Requirement: Audio is Opus, 16 kHz, mono, 20 ms per packet
`Siri::send` SHALL take one Opus packet of 20 ms of 16 kHz mono audio. A caller should send one
packet every 20 ms. A packet over 65535 bytes SHALL fail with
`Error::InvalidArgument(Argument::PacketSize)`, checked before the closed and ended checks.

#### Scenario: Packet too large
- **WHEN** `send` is called with a packet of 70000 bytes
- **THEN** it fails with `Error::InvalidArgument(Argument::PacketSize)` and nothing is sent

### Requirement: Each send takes the packet in the form its protocol keeps
`companion::Siri::send` SHALL take a `&[u8]` and copy the packet into one buffer with the other
packets that are not sent yet. `mrp::Siri::send` SHALL take `impl Into<Bytes>` and keep the packet
without a copy. `ratv::Siri::send` SHALL take a `&[u8]`.

#### Scenario: MRP packet as Bytes
- **WHEN** a caller passes a `Bytes` packet to `mrp::Siri::send`
- **THEN** the library keeps that packet without a copy until it is sent

### Requirement: Companion sends audio in events of 100 ms
Over Companion, the library SHALL send the audio in `_siA` events of 5 packets (100 ms) and the
rest with `finish`. It SHALL send events no faster than real time: one event at most each 100 ms
of audio. A late event SHALL NOT make later events go faster. The first event SHALL be sent
without a wait.

#### Scenario: Ten packets at once
- **WHEN** a caller sends 10 packets without a wait
- **THEN** the device gets the first event at once and the second about 100 ms later

### Requirement: A full outbox keeps the audio
When a send fails with `Error::QueueFull`, the audio SHALL be kept and sent with the next call.
A caller should not send it again. Over Companion, the audio SHALL also be kept when the future
of `send` or `push_pcm` is dropped.

#### Scenario: Outbox full
- **WHEN** `send` fails with `Error::QueueFull` and the next `send` works
- **THEN** the device gets the packet of the failed call once, before the new packet

### Requirement: MRP start registers a voice input device and holds the Siri button
MRP `start_siri` SHALL register a voice input device for Opus, 16 kHz, mono on the first use on a
connection, then send the Siri button down, and return right after the press. A registration
that the device answers with an error code SHALL fail with an MRP device error that holds the
code (`Error::mrp_device_code`).

#### Scenario: Second Siri on one connection
- **WHEN** `start_siri` is called a second time on the same MRP connection
- **THEN** no new registration is sent; only the Siri button down

### Requirement: MRP keeps audio until the device records
Over MRP, the library SHALL keep the audio until the device reports that it records after the
Siri button down, because audio sent before is lost. It SHALL then send the kept packets in
order, one voice input message per packet, with a sample time that grows by 320 for each packet.

#### Scenario: Audio before recording
- **WHEN** the caller sends 3 packets before the device reports that it records
- **THEN** no packet is sent before the report
- **AND** the next `send` or `finish` after the report sends the 3 kept packets first, at sample times 0, 320 and 640

### Requirement: MRP gives up when the device does not record
Over MRP, `send` and `push_pcm` SHALL fail with `Error::SiriNotRecording` and drop the kept
audio when more than 1500 packets (30 s) are kept while the device does not record. `finish`
SHALL wait at most `ClientOptions::timeout` for the device to record and then fail with
`Error::SiriNotRecording`, or with `Error::Closed` if the connection closes while it waits. The
device does not record when Siri is off in its settings.

#### Scenario: Siri off over MRP
- **WHEN** the device never reports recording and `finish` is called with kept audio
- **THEN** `finish` fails with `Error::SiriNotRecording` after `timeout`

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

### Requirement: Dropping a Siri releases it
When a `Siri` is dropped without `finish`, or after a `finish` that failed before the release was
sent, the library SHALL queue the release, skipping the outbox size limit. It SHALL NOT queue a
message of the release that was already sent, the Siri key up when the key press was not sent, or
`_siriStop` when the `Siri` read that the start was not sent or a Menu key ended the session (see
`ended`). A Menu key down before that read still sends its `_siriStop`. The next `start_siri`
SHALL then work.

#### Scenario: Dropped while held
- **WHEN** a caller drops a `Siri` after the start
- **THEN** the device gets the release

#### Scenario: Dropped after an endpoint
- **WHEN** the device sent an endpoint after audio was sent and the caller drops the `Siri`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and then `_siriStop`

#### Scenario: Dropped after a Menu key
- **WHEN** a Menu key ended the session and the caller drops the `Siri`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and no `_siriStop`

#### Scenario: Menu before the start error is read
- **WHEN** the device stops reading after the Siri key answers, `_siriStart` is still in the outbox, the caller presses Menu over the same connection, and the caller calls `finish` after the time limit of `_siriStart`
- **THEN** `_siriStart` is removed from the outbox, the `_siriStop` of the Menu key stays queued and is sent without a `_siriStart` when the device reads, and `finish` queues `_hidC` 10 with `_hBtS` 2 and no second `_siriStop`

#### Scenario: The start error is read before Menu
- **WHEN** `_siriStart` was still in the outbox after its time limit, `send` removed it and returned `Error::SendTimeout`, the caller then presses Menu over the same connection and then drops the `Siri`
- **THEN** no `_siriStop` is sent, by the Menu key or by the drop

### Requirement: The device endpoint is answered
When the device sends the Companion `_siriEndpoint` request, the library SHALL answer it with the
error response of a request without a handler, as the iPhone remote has none: the same `_x`
(transaction id), `_rT` 0, `_ec` 58822, `_ed` "RPErrorDomain", an empty content, no `_em` and no
`_i`. The answer SHALL skip the outbox size limit. The library SHALL send `Event::SiriEndpoint`
to the receivers of `events()`.

#### Scenario: Endpoint request
- **WHEN** the device sends `_siriEndpoint`
- **THEN** it gets a response with the `_x` of its request, `_ec` 58822 and `_ed` "RPErrorDomain", and the receivers of `events()` get `Event::SiriEndpoint`

### Requirement: PCM input
`Siri::push_pcm` (its feature gate is in `build-features-and-platforms`) SHALL take
signed 16-bit, 16 kHz, mono PCM in chunks of any size and encode each 20 ms frame as one Opus
packet. `finish` SHALL encode the last part frame, filled with silence, except over MRP after a
give-up (see "MRP finish keeps the not-recording error of a send"). A caller should not mix
`push_pcm` with `send`.

#### Scenario: Chunks that do not match frames
- **WHEN** a caller pushes 100 samples and then 600 samples, and calls `finish`
- **THEN** three packets are made: two full frames and one with the last 60 samples and silence

### Requirement: VoiceEncoder makes the Opus packets
`ratv_mrp::VoiceEncoder` SHALL take signed 16-bit, 16 kHz, mono PCM in chunks of any size.
`push` SHALL hand each complete 20 ms frame to the callback as one Opus packet. `flush` SHALL
fill the last frame with silence and encode it, and SHALL do nothing when no samples are left.

#### Scenario: Flush without samples
- **WHEN** a caller pushes exactly 320 samples and then calls `flush`
- **THEN** `push` gives one packet and `flush` gives none

### Requirement: Siri is safe to move and hides the audio
`Siri` SHALL be `Send`, so it can move to another task. It SHALL be `#[non_exhaustive]`, so a
`match` outside the crate needs a wildcard arm. Its `Debug` output SHALL show counts and flags
and SHALL NOT show audio. It SHALL hold a clone of its client, so the connection stays open
while it exists.

#### Scenario: Debug output
- **WHEN** a caller formats a Companion `Siri` with one kept packet with `{:?}`
- **THEN** the text is `Companion(Siri { packets: 0, kept: 1, held: true, ended: false, ptt_flags: false, .. })`

### Requirement: The docs name the tvOS versions where MRP Siri works
The documentation of `Siri::Mrp` SHALL state that tvOS 27.2 and 27.2.1 record the MRP audio but
do not hear it, and that tvOS 26.6.1 and 27.3 hear it. The documentation of
`mrp::Client::start_siri` SHALL state that tvOS 27.2 and 27.2.1 record the audio but do not hear
it.

#### Scenario: Developer picks a protocol
- **WHEN** a developer reads the docs of `Siri::Mrp`
- **THEN** the docs say that tvOS 27.2 and 27.2.1 record the MRP audio but do not hear it

### Requirement: The docs give the guidance for a Siri answer over Companion
The documentation of `Siri::finish` SHALL tell callers to keep the Companion connection open
until Siri has answered, for example for 20 s after `finish`, and to call `finish` before the
device stops listening, because on tvOS 27.2.1 the Siri layer could stay on screen and block
navigation for some minutes. It SHALL name `Event::SiriEndpoint` as the sign that the device
stopped listening.

#### Scenario: Developer ends a Siri request
- **WHEN** a developer reads the docs of `Siri::finish`
- **THEN** the docs say to keep the connection open for about 20 s and to call `finish` before the device stops listening, and they name `Event::SiriEndpoint`

### Requirement: MRP finish keeps the not-recording error of a send
Over MRP, when `send` or `push_pcm` failed with `Error::SiriNotRecording` and dropped the kept
audio, and no audio was kept or sent after that, `finish` SHALL release Siri and then fail with
`Error::SiriNotRecording`, not with `Error::SiriNoAudio`. If the release fails, it SHALL fail with
the error of the release. The give-up of `push_pcm` SHALL also drop the last part frame.

#### Scenario: Siri off and finish after the send failed
- **WHEN** over MRP the device never records, `send` fails with `Error::SiriNotRecording` after 30 s of kept audio, and the caller then calls `finish`
- **THEN** the Siri button up is sent and `finish` fails with `Error::SiriNotRecording`

### Requirement: Allocations of the handle Siri send
Over Companion, `ratv::Siri::send` SHALL pass the slice to `companion::Siri::send`, and a send
that sends no event SHALL NOT allocate once the buffers have grown. Over MRP, it SHALL copy the
packet into a new `Bytes`: a send SHALL allocate twice, for the copy and for its reference count.

#### Scenario: Companion packets between events
- **WHEN** a caller sends the first to the fourth packet after an event over Companion
- **THEN** none of these sends allocates

#### Scenario: MRP packet
- **WHEN** a caller sends a packet over MRP while the device records
- **THEN** the send allocates twice, for the copy and its reference count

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
When a Menu key down event is sent over a Companion connection while a `Siri` of that connection
has queued `_siriStart` and no `_siriStop`, and has not read that the start was not sent, the
library SHALL send `_siriStop` before the key event, skipping the outbox size limit, and only
once for that session. `Siri::ended` SHALL then be true, audio given after that SHALL NOT be sent
and the call SHALL return `Ok`, and `finish` SHALL send the key release.

#### Scenario: Menu while Siri is held
- **WHEN** a `Siri` over Companion exists and the caller presses Menu over the same connection
- **THEN** the device gets `_siriStop` and then the Menu key, and `ended` is true

#### Scenario: Finish after Menu
- **WHEN** Menu ended the session and the caller calls `finish`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and no `_siriStop`, and `finish` returns `Ok`

#### Scenario: Menu after the Siri read that the start was not sent
- **WHEN** `send` returned `Error::SendTimeout` for `_siriStart`, and the caller then presses Menu over the same connection
- **THEN** the device gets the Menu key and no `_siriStop`, and `ended` stays false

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

### Requirement: A Menu click ends the Companion Siri session
A click of the Menu key over Companion (`click`, one `_hidC` message with `_hBtS` 0) SHALL count
as a Menu key down event for the rule "A Menu key ends the Companion Siri session": `_siriStop`
is sent before the click under the same conditions. The session SHALL be ended also when the
click then fails.

#### Scenario: Menu click while Siri is held
- **WHEN** a `Siri` over Companion exists and the caller calls `click` with the Menu key over the same connection
- **THEN** the device gets `_siriStop` and then `_hidC` with the Menu code and `_hBtS` 0, and `ended` is true

#### Scenario: Menu click with a full outbox
- **WHEN** a `Siri` over Companion exists, the outbox is over 1 MiB, and the caller calls `click` with the Menu key over the same connection
- **THEN** the click fails with `Error::QueueFull`, the device gets `_siriStop`, and `ended` is true

#### Scenario: Menu click without a Siri session
- **WHEN** no `Siri` of the connection exists and the caller calls `click` with the Menu key
- **THEN** the device gets the `_hidC` message and no `_siriStop`
