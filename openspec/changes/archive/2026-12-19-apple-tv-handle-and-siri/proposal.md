# Proposal

## Why

This change records the behavior that exists at commit `eb855fe`: the `AppleTv` handle over
Companion and MRP, the error model that callers act on, and Siri voice input. It adds no code.

## What Changes

- Record the `AppleTv` handle: connect of both protocols in parallel, `from_clients`,
  `connect_missing`, the open state of each protocol, the protocol table ("A, else B"),
  `NotConnected`, the order of argument and state errors, `refresh`, `closed`,
  `closed_protocol` and `close`.
- Record the error model: the `Error` variants and `Argument` values that callers match, and
  the `is_*` helpers that look through failed pairing steps.
- Record Siri voice input: `start_siri` over Companion, else MRP, the audio format and limits,
  `finish`, `ended`, the device endpoint rules, and the tvOS versions where MRP Siri works.
- Record the durable decisions behind them as ADRs 0014 to 0017.

No public API is added, changed or removed.

## Capabilities

### New Capabilities

- `apple-tv-handle`: one handle for a device over Companion and MRP: connect, the choice of
  protocol for each call, the state of each protocol, refresh and close.
- `error-model`: the typed errors of the library and the helpers that tell a caller what to do
  with an error.
- `siri-voice-input`: send voice to Siri over Companion or MRP and release Siri.

### Modified Capabilities

None.

## Impact

- Documentation only. No code, dependency or public API changes.
- Protocol messages used by this behavior: Companion `_siriStart`, `_siA`, `_siriStop`,
  `_siriEndpoint` and `SiriStatus`; MRP `RegisterVoiceInputDeviceMessage`,
  `SendButtonEventMessage` (Siri button), `SetRecordingStateMessage` and
  `SendVoiceInputMessage`.
- tvOS versions named in the specs, from the README and the code docs: MRP Siri works on
  tvOS 26.6.1 and 27.3, and not on 27.2 and 27.2.1. Siri over Companion was tested on tvOS 27.2.1.
- Related capabilities of other changes, linked by name only: `connection-lifecycle`,
  `companion-connection`, `mrp-connection`, `hap-pairing`, `keys-and-touch`,
  `playback-control`, `device-services`, `volume-and-outputs`, `merged-now-playing`,
  `logging-and-privacy` and `build-features-and-platforms`.
