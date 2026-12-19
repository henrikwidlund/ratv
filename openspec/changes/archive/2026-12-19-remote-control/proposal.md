# Proposal

## Why

This backfill records how the library controls an Apple TV today: keys, touch, playback, the
Companion services, and volume with the AirPlay output devices. It adds no new code; it writes
down the behavior at commit `eb855fe` so that later changes have a spec to build against.

## What Changes

- Specs for the existing remote control behavior: `Key` and its mapping to Companion HID
  commands and MRP buttons, `press`, `double_tap`, `hold`, `key_down` with `KeyHold`, `key`,
  `swipe` and `tap`; the release guards.
- Specs for playback: routing by the app's MRP command list, the wait for that list after
  connect, the Companion fallbacks, `play_pause` in the screensaver, fast forward and rewind
  with `ClientOptions::skip_only_apps`, rates, shuffle, repeat, chapters, languages, rating and
  the play queue.
- Specs for the Companion services: power state and wake timing, apps, accounts, text input,
  and the flags `media_controls`, `siri_enabled` and `guide_supported`.
- Specs for volume, mute and the AirPlay output devices over MRP and Companion.
- ADRs 0018 to 0021 for the lasting decisions behind this behavior.

No public API changes. Not breaking.

## Capabilities

### New Capabilities

- `keys-and-touch`: remote keys, held keys and touch input, and the rule that each press and
  touch is released.
- `playback-control`: playback commands and how they follow the command list of the app.
- `device-services`: the Companion services for power, apps, accounts and text input, and the
  flags the device reports.
- `volume-and-outputs`: volume, mute and the AirPlay output devices.

### Modified Capabilities

None.

## Impact

- Protocol messages the specified behavior depends on: Companion `_hidC`, `_hidT`,
  `_mcc`, `_launchApp`, `FetchLaunchableApplicationsEvent`, `FetchUserAccountsEvent`,
  `SwitchUserAccountEvent`, `FetchAttentionState`, `FetchSupportedActionsEvent`, `_systemInfo`,
  `_tiStart`, `_tiStop`, `_tiC`, and the events
  `_iMC`, `SystemStatus`, `TVSystemStatus`, `SiriStatus` and `SupportedActions`; MRP
  `SendButtonEventMessage`, `SendCommandMessage` with its result, `SetVolumeMessage`,
  `SetVolumeMutedMessage`, the volume queries and change messages, `UpdateOutputDeviceMessage`
  and `ModifyOutputContextRequestMessage`.
- tvOS versions named in ADR 0019 and the README: 26.6.1, 27.2, 27.2.1 and 27.3.
- Documentation only. No code, no dependencies.
