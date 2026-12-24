# Spec Delta

## MODIFIED Requirements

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
