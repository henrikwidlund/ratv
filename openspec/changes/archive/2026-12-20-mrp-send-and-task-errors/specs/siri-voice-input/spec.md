# Spec Delta

## MODIFIED Requirements

### Requirement: finish without audio fails with SiriNoAudio
When no audio was sent, `finish` SHALL still release Siri and then fail with
`Error::SiriNoAudio`, except over MRP after a send gave up (see "MRP finish keeps the
not-recording error of a send"). If the release fails, it SHALL fail with the error of the release.

#### Scenario: No audio given
- **WHEN** a caller calls `finish` without sending audio
- **THEN** the release is sent and `finish` fails with `Error::SiriNoAudio`

### Requirement: PCM input
`Siri::push_pcm` (its feature gate is in `build-features-and-platforms`) SHALL take
signed 16-bit, 16 kHz, mono PCM in chunks of any size and encode each 20 ms frame as one Opus
packet. `finish` SHALL encode the last part frame, filled with silence, except over MRP after a
give-up (see "MRP finish keeps the not-recording error of a send"). A caller should not mix
`push_pcm` with `send`.

#### Scenario: Chunks that do not match frames
- **WHEN** a caller pushes 100 samples and then 600 samples, and calls `finish`
- **THEN** three packets are made: two full frames and one with the last 60 samples and silence

## ADDED Requirements

### Requirement: MRP finish keeps the not-recording error of a send
Over MRP, when `send` or `push_pcm` failed with `Error::SiriNotRecording` and dropped the kept
audio, and no audio was kept or sent after that, `finish` SHALL release Siri and then fail with
`Error::SiriNotRecording`, not with `Error::SiriNoAudio`. If the release fails, it SHALL fail with
the error of the release. The give-up of `push_pcm` SHALL also drop the last part frame.

#### Scenario: Siri off and finish after the send failed
- **WHEN** over MRP the device never records, `send` fails with `Error::SiriNotRecording` after 30 s of kept audio, and the caller then calls `finish`
- **THEN** the Siri button up is sent and `finish` fails with `Error::SiriNotRecording`
