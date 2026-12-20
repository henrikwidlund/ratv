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
`Error::Closed`, unless the device stopped recording over Companion before. `Siri::finish` on a
closed connection SHALL fail with `Error::Closed`, unless the device ended the session over
Companion after audio was sent.

#### Scenario: Siri kept over a close
- **WHEN** a `Siri` exists, the connection is closed, and `send` is called
- **THEN** `send` fails with `Error::Closed`

#### Scenario: Finish after a close
- **WHEN** a `Siri` exists, the device did not end the session, the connection is closed, and `finish` is called
- **THEN** `finish` fails with `Error::Closed`

### Requirement: Companion start message
Companion `start_siri` SHALL send a `_siriStart` request with `_vtDurMs` 0 and `_vtTwoShotSec` 0 and
wait for its answer. With `SiriOptions::ptt_flags`, which is off by default, it SHALL also send
`_isVT` 0 and `_pttEligible` 1 with the start and the stop. When the start was not sent, no release
SHALL be sent.

#### Scenario: Default options
- **WHEN** `start_siri` is called with `SiriOptions::default()`
- **THEN** the device gets `_siriStart` without `_isVT` and `_pttEligible`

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
`Siri::finish` SHALL send the audio that is left and then release Siri: `_siriStop` over
Companion, the Siri button up over MRP. The release SHALL skip the outbox size limit. When the
outbox is full, `finish` SHALL fail with `Error::QueueFull`, the rest of the audio SHALL NOT be
sent, and Siri SHALL be released.

#### Scenario: Normal finish
- **WHEN** a caller sends audio and calls `finish`
- **THEN** the device gets the rest of the audio and then the release, and the device answers

### Requirement: A finish that fails still releases Siri
When `finish` fails before it sends the release, for example with `Error::SiriNotRecording` over
MRP or with a send error of the audio, Siri SHALL be released as when a `Siri` is dropped. Over
Companion, after the device ended the session (see `ended`), no release SHALL be sent.

#### Scenario: MRP device does not record
- **WHEN** over MRP the device never reports recording and `finish` fails with `Error::SiriNotRecording`
- **THEN** the Siri button up is still queued, and the next `start_siri` on that connection works

### Requirement: A release that is not sent in time is sent later
When the Companion release of `finish` fails with `Error::SendTimeout`, the library SHALL queue
it again and send it later without a time limit, so the device does not keep Siri held. It SHALL
NOT be queued again when the connection closes first, or when the device ended the session after
audio was sent.

#### Scenario: Device does not read
- **WHEN** the device stops reading and the release of `finish` fails with `Error::SendTimeout`
- **THEN** the release is sent once the device reads again

### Requirement: finish without audio fails with SiriNoAudio
When no audio was sent, `finish` SHALL still release Siri and then fail with
`Error::SiriNoAudio`, except over MRP after a send gave up (see "MRP finish keeps the
not-recording error of a send"). If the release fails, it SHALL fail with the error of the release.

#### Scenario: No audio given
- **WHEN** a caller calls `finish` without sending audio
- **THEN** the release is sent and `finish` fails with `Error::SiriNoAudio`

### Requirement: Dropping a Siri releases it
When a `Siri` is dropped without `finish`, or after a `finish` that failed before the release was
sent, the library SHALL queue the release, skipping the outbox size limit. It SHALL NOT queue it
when the release was already sent, when the start was not sent, or, over Companion, when the
device ended the session after audio was sent. The next `start_siri` on that connection SHALL
then work.

#### Scenario: Dropped while held
- **WHEN** a caller drops a `Siri` after the start
- **THEN** the device gets the release

### Requirement: The device endpoint is answered
When the device sends the Companion `_siriEndpoint` request, the library SHALL answer it with an
empty response with the same `_x` (transaction id), skipping the outbox size limit, and send
`Event::SiriEndpoint` to the receivers of `events()`.

#### Scenario: Endpoint request
- **WHEN** the device sends `_siriEndpoint`
- **THEN** it gets an empty response with the `_x` of its request

### Requirement: The endpoint after audio ends the session
Over Companion, `Siri::ended` SHALL become true when the device sends an endpoint after the first
audio was sent. Audio given after that SHALL NOT be sent and the call SHALL return `Ok`. `finish`
SHALL then send no release and SHALL NOT fail with `Error::Closed`. Over MRP, `ended` SHALL
always be false. With push-to-talk, tvOS 26 stops recording only after `finish`.

#### Scenario: Device stops listening
- **WHEN** the device sends an endpoint after audio was sent, and the caller calls `finish`
- **THEN** `finish` returns `Ok` and no `_siriStop` is sent

### Requirement: An endpoint before the first audio belongs to an earlier session
Over Companion, an endpoint that the device sends before the first audio of a `Siri` is sent
SHALL NOT count: `ended` SHALL stay false and the audio SHALL be sent.

#### Scenario: Quick second session
- **WHEN** a second `Siri` starts and the device sends the endpoint of the first session before any audio of the second is sent
- **THEN** `ended` is false and the audio of the second session is sent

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
device stops recording, because on tvOS 27.2.1 the Siri layer could stay on screen and block
navigation for some minutes.

#### Scenario: Developer ends a Siri request
- **WHEN** a developer reads the docs of `Siri::finish`
- **THEN** the docs say to keep the connection open for about 20 s and to call `finish` before `ended` is true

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
