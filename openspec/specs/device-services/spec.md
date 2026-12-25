# device-services Specification

## Purpose

Lets a caller use the Companion services of an Apple TV: power, apps, user accounts and text input,
and read the flags that say what the current app and screen support. Which protocol each call needs,
and the error without it, is in `apple-tv-handle`.

## Requirements

### Requirement: Power state on request
`power_state` SHALL send `FetchAttentionState` and return the state of the answer: 1 is
`Asleep`, 2 `Screensaver`, 3 `Awake`, 4 `Idle`, and any other value `Unknown`.
`AttentionState::is_on` SHALL be true for `Screensaver`, `Awake` and `Idle`.

#### Scenario: Device in the screensaver
- **WHEN** the device answers `FetchAttentionState` with state 2
- **THEN** `power_state` returns `AttentionState::Screensaver`

### Requirement: Last known power state
`last_power_state` SHALL return the last power state without a request. Each `SystemStatus` or
`TVSystemStatus` event SHALL set it, also an unknown state. A fetch answer, from the connect, from
`refresh` or from `power_state`, SHALL set it only while there was no event and no known fetch
answer, and an `Unknown` answer SHALL NOT be stored. It SHALL be `Unknown` while the device has not
said. A wake by `play_pause` sets it to `Awake` for a time, see `playback-control`.

#### Scenario: Event before the fetch answer
- **WHEN** the device sends a `SystemStatus` event with `Awake` before it answers the connect fetch with `Asleep`
- **THEN** `last_power_state` returns `Awake`

#### Scenario: Power state from refresh
- **WHEN** the device answered the connect power fetch with an unknown state and answers the power fetch of `refresh` with state 2
- **THEN** `last_power_state` returns `Screensaver`

### Requirement: Turn off records the start of the sleep
`turn_off` SHALL press the `Sleep` key over Companion. When a Companion `press` or `click` of
`Sleep` works, also one from `turn_off`, and no sleep start is known, the client SHALL store the
time as the sleep start. An `Asleep` event SHALL store it in the same way. An `Awake`,
`Screensaver` or `Idle` event SHALL clear it, and so SHALL a Companion `press` or `click` of
`Wake` that works and was sent 6 s or more after the start, also one from `turn_on`. Other key
calls SHALL NOT change it.

#### Scenario: Sleep from another remote
- **WHEN** no sleep start is known and the device sends an `Asleep` event
- **THEN** the time of the event is the start of the sleep

#### Scenario: Turn off again after a wake
- **WHEN** the caller calls `turn_off`, `turn_on`, and right after its `Wake` press `turn_off` and `turn_on` again
- **THEN** the second `Wake` key is pressed about 6 s after the second `turn_off`

#### Scenario: Turn off while asleep
- **WHEN** the device sent an `Asleep` event 4 s ago and the caller calls `turn_off` and then `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the event

#### Scenario: Sleep key press
- **WHEN** the caller presses `Key::Sleep` over Companion and right after it calls `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the `Sleep` press

#### Scenario: Wake key press after the wait
- **WHEN** the caller calls `turn_off`, presses `Key::Wake` 7 s later, and then calls `turn_off` and `turn_on`
- **THEN** the second `Wake` is pressed about 6 s after the second `turn_off`

#### Scenario: Wake key press too early
- **WHEN** the caller calls `turn_off`, presses `Key::Wake` right after it, and then calls `turn_on`
- **THEN** the `Wake` of `turn_on` is pressed about 6 s after the `turn_off`

#### Scenario: Sleep key click
- **WHEN** the caller calls `click(Key::Sleep)` over Companion and right after it calls `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the `Sleep` click

#### Scenario: Wake key click after the wait
- **WHEN** the caller calls `turn_off`, calls `click(Key::Wake)` over Companion 7 s later, and then calls `turn_off` and `turn_on`
- **THEN** the second `Wake` is pressed about 6 s after the second `turn_off`

#### Scenario: A click that the device refuses
- **WHEN** no sleep start is known, the device answers `click(Key::Sleep)` with an error, and the caller calls `turn_on`
- **THEN** the `Wake` key is pressed at once

### Requirement: Turn on waits until a wake can work
tvOS 27 ignores a wake that comes less than about 5 s after the device starts to sleep. `turn_on`
SHALL therefore wait until 6 s have passed since the known start of the sleep, and then press the
`Wake` key. Without a known sleep start it SHALL press `Wake` at once. A sleep that started before
the connection was made is not known. `Ok` SHALL NOT mean that the device woke. Commands sent after
`turn_on` work, also before `power_state` returns `Awake`, which takes about 5 s.

#### Scenario: Wake right after sleep
- **WHEN** the caller calls `turn_off` and 1 s later `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the sleep started

### Requirement: Launch an app or open a URL
`launch_app(bundle_id)` SHALL send `_launchApp` with the bundle id in `_bundleID`. `open_url(url)`
SHALL send `_launchApp` with the URL in `_urlS`; the device opens it in the app that handles it.
Both SHALL wait for the answer of the device.

#### Scenario: Launch by bundle id
- **WHEN** the caller calls `launch_app("com.netflix.Netflix")`
- **THEN** the device gets `_launchApp` with `_bundleID` set to `com.netflix.Netflix`

### Requirement: List installed apps
`apps` SHALL send `FetchLaunchableApplicationsEvent` and return one `App` for each entry of the
answer that has a text key and a text value: the key is the bundle id and the value the name. Other
entries SHALL be skipped. An answer without a content dictionary SHALL fail with a Companion error.
Not all tvOS versions answer this request.

#### Scenario: Entry that is not text
- **WHEN** the answer has two text entries and one entry with a number value
- **THEN** `apps` returns two apps

### Requirement: User accounts
`accounts` SHALL send `FetchUserAccountsEvent` and return one `Account` (id and name) for each text
entry of the answer, as `apps` does. `switch_account(id)` SHALL send `SwitchUserAccountEvent` with
the id in `SwitchAccountID`. On tvOS 26.6.1, `switch_account` switched one time, but switching back
to the first account failed.

#### Scenario: Switch
- **WHEN** the caller calls `switch_account` with an id from `accounts`
- **THEN** the device gets `SwitchUserAccountEvent` with that id

### Requirement: Read the focused text field
Each text call SHALL start the text session again: it SHALL send `_tiStop` and `_tiStart`, and read
the focused field from the `_tiStart` answer. `text` SHALL return the text before the cursor, and
`None` when no text field has focus.

#### Scenario: No text field
- **WHEN** no text field has focus and the caller calls `text`
- **THEN** the call returns `Ok(None)`

### Requirement: Change the focused text field
`set_text` SHALL replace the text, `append_text` SHALL insert text at the cursor and `clear_text`
SHALL remove all text, each with `_tiC` events. Each SHALL fail with `Error::NoTextField` when no
text field has focus. Text calls made at the same time are not supported, because each call starts
the text session again.

#### Scenario: No text field
- **WHEN** no text field has focus and the caller calls `set_text("abc")`
- **THEN** the call fails with `Error::NoTextField` and no `_tiC` event is sent

#### Scenario: Append empty text
- **WHEN** a text field has focus and the caller calls `append_text("")`
- **THEN** the call returns `Ok` and no `_tiC` event is sent

### Requirement: A failed set_text keeps the old text
`set_text` with text SHALL queue the clear event and the insert event together, or neither. When the
insert does not fit, for example with text that is too large (`Error::is_too_large`), the call SHALL
fail and the old text SHALL stay.

#### Scenario: Text too large
- **WHEN** the caller calls `set_text` with text larger than the largest Companion message
- **THEN** the call fails with an error where `is_too_large` is true and the field keeps its text

### Requirement: Media control flags
`media_controls` SHALL return the flags of the last `_iMC` event (`_mcF`). The device usually sends
the flags during connect. `media_controls` SHALL be `None` until the device sent flags. The flags
are not zero while a player is in front, also when it is paused. With a paused app in the
background and the Home Screen in front, they can stay not zero or be 0. So a value that is not
zero does not mean that a player is in front.

#### Scenario: Flags event
- **WHEN** the device sends `_iMC` with `_mcF` 0x0003
- **THEN** `media_controls` has `PLAY` and `PAUSE` set

### Requirement: Media control flag values
`MediaControlFlags` SHALL have the constants `PLAY` 0x0001, `PAUSE` 0x0002, `NEXT_TRACK` 0x0004,
`PREVIOUS_TRACK` 0x0008, `FAST_FORWARD` 0x0010, `REWIND` 0x0020, `VOLUME` 0x0100,
`SKIP_FORWARD` 0x0200 and `SKIP_BACKWARD` 0x0400, each of type `MediaControlFlags`. `contains`
SHALL take a `MediaControlFlags` and be true when all its bits are set, and `is_empty` when no bit
is set.

#### Scenario: Two bits
- **WHEN** the flags are 0x0003
- **THEN** `contains(MediaControlFlags::PLAY | MediaControlFlags::PAUSE)` is true and `is_empty()` is false

### Requirement: Siri setting
`siri_enabled` SHALL be read at connect from the answer to `FetchSiriStatus` when that answer
holds Siri information that can be read, else from the system info answer. It SHALL be updated
with each `SiriStatus` event, which the device also sends when the user account changed; an event
that comes before the connect answers has priority over them. It SHALL be `None` when the device
does not say.

#### Scenario: Siri turned off
- **WHEN** the device sends a `SiriStatus` event that says Siri is off
- **THEN** `siri_enabled` returns `Some(false)`

#### Scenario: The fetch and the system info differ
- **WHEN** the system info answer says Siri is on and the `FetchSiriStatus` answer says Siri is off
- **THEN** `siri_enabled` returns `Some(false)`

#### Scenario: The fetch is refused
- **WHEN** the device answers `FetchSiriStatus` with an error and the system info answer says Siri is on
- **THEN** `siri_enabled` returns `Some(true)`

### Requirement: Guide support of the current screen
`guide_supported` SHALL be true when the Guide button does something on the current screen, from the
`SupportedActions` answer at connect and from each `ScreenChanged` event. It SHALL be `None` while
the device has not said. The `ScreenChanged` event that answers the connect fetch SHALL NOT be sent
to `events()`. When the connect fetch got no answer, the first such event SHALL be sent.

#### Scenario: Connect fetch answered
- **WHEN** the device answers the connect fetch with a `SupportedActions` event with `GuideSupportedKey` true
- **THEN** `guide_supported` returns `Some(true)` and `events()` gets no `ScreenChanged` for it

### Requirement: What a screen change tells
`Event::ScreenChanged` SHALL come only when the device sends it, and the device does not send it
for a pause or for moves in menus. The event names no app, so it SHALL NOT be used to find the app
in front.

#### Scenario: A pause
- **WHEN** the user pauses a video
- **THEN** no `ScreenChanged` event comes for the pause

### Requirement: Flags keep their last value
`last_power_state`, `media_controls`, `siri_enabled` and `guide_supported` of `companion::Client`
SHALL keep their last value after the connection closes. They are what the device reports. What
`AppleTv` returns for them without an open Companion connection is in `apple-tv-handle`.

#### Scenario: After a close
- **WHEN** the Companion connection closes after the device sent `Awake`
- **THEN** `companion::Client::last_power_state` still returns `Awake`

### Requirement: Turn on fails at once on a closed connection
`turn_on` SHALL fail with `Error::Closed` at once when the Companion connection is closed, without
the wait after a sleep.

#### Scenario: Closed right after sleep
- **WHEN** the caller calls `turn_off`, closes the connection and calls `turn_on`
- **THEN** `turn_on` fails with `Error::Closed` without a wait

### Requirement: The text field comes from the _tiStart answer
The library SHALL read the focused text field from the keyed archive in `_tiD` of the `_tiStart`
answer. An answer without `_tiD` SHALL mean that no text field has focus. The text SHALL be
`contextBeforeInput` of the document state, and empty when it is not set or `$null`. A `_tiD`
that is not a binary plist, or that has no session UUID, SHALL fail with
`Error::Companion(InvalidField)`.

#### Scenario: A field with no text
- **WHEN** the `_tiStart` answer has a `_tiD` archive whose `contextBeforeInput` is `$null`
- **THEN** `text` returns `Ok(Some(""))`

#### Scenario: Data that is not a plist
- **WHEN** the `_tiStart` answer has a `_tiD` that is not a binary plist
- **THEN** the text call fails with `Error::Companion(InvalidField("_tiD"))`

### Requirement: Media control flags join with |
`|` on two `MediaControlFlags` SHALL give the flags with the bits of both.

#### Scenario: Play and volume
- **WHEN** a caller joins `MediaControlFlags::PLAY | MediaControlFlags::VOLUME`
- **THEN** the result is `MediaControlFlags(0x0101)`
