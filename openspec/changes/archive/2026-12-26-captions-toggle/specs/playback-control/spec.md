# Spec Delta

## ADDED Requirements

### Requirement: toggle_captions uses the form of the device
`companion::Client::toggle_captions` SHALL turn the captions of the playing item on or off, as
the captions button of the iPhone remote does. It SHALL use the captions request when the
`_systemInfo` answer of the connect has no `_sv`, an `_sv` that cannot be read, or an `_sv` of
"600.20" or later, and the caption setting command in every other case. The form SHALL be set
one time at connect.

#### Scenario: A device with a new source version
- **WHEN** the device answered `_systemInfo` with `_sv` "715.2", reported captions off, and the caller calls `toggle_captions`
- **THEN** the device gets the request `ToggleCaptions` and no media control command

#### Scenario: A device with an older source version
- **WHEN** the device answered `_systemInfo` with `_sv` "600.3" and the caller calls `toggle_captions`
- **THEN** the device gets media control command 13 and no `ToggleCaptions`

#### Scenario: A device without a source version
- **WHEN** the device answered `_systemInfo` without `_sv`, reported captions off, and the caller calls `toggle_captions`
- **THEN** the device gets the request `ToggleCaptions`

### Requirement: The source version is compared part by part
The `_sv` value SHALL be split at each `.`, and each part SHALL be read as a number without a
sign. The parts SHALL be compared from the left as numbers, and a missing part SHALL count as 0.
A value that is not a string, or that has a part that is empty, is not a number or does not fit
in 32 bits, SHALL count as a value that cannot be read.

#### Scenario: Parts are numbers
- **WHEN** the device answered `_systemInfo` with `_sv` "600.20.1"
- **THEN** `toggle_captions` uses the captions request

#### Scenario: A shorter version
- **WHEN** the device answered `_systemInfo` with `_sv` "600"
- **THEN** `toggle_captions` uses the caption setting command

#### Scenario: A value that is not a version
- **WHEN** the device answered `_systemInfo` with `_sv` "abc"
- **THEN** `toggle_captions` uses the captions request

#### Scenario: A bad part after a part that is before 600
- **WHEN** the device answered `_systemInfo` with `_sv` "550.x"
- **THEN** the value cannot be read, and `toggle_captions` uses the captions request

### Requirement: The captions request sends the wanted state
With the captions request, `toggle_captions` SHALL read `captions_enabled` of the Companion now
playing value. It SHALL send the request `ToggleCaptions` with `CaptionsEnabled` as the string
"YES" when the value is false, and as the string "NO" when the value is true. When the value is
`None`, the call SHALL fail with `Error::CaptionsUnknown` and SHALL send nothing, because the
iPhone remote ignores the button then.

#### Scenario: Captions are off
- **WHEN** the device reported `captionsEnabled` false and the caller calls `toggle_captions`
- **THEN** the device gets `ToggleCaptions` with `CaptionsEnabled` "YES" as a string

#### Scenario: Captions are on
- **WHEN** the device reported `captionsEnabled` true and the caller calls `toggle_captions`
- **THEN** the device gets `ToggleCaptions` with `CaptionsEnabled` "NO" as a string

#### Scenario: The caption state is not known
- **WHEN** the device sent no `captionsEnabled` and the caller calls `toggle_captions`
- **THEN** the call fails with `Error::CaptionsUnknown` and the device gets no message

### Requirement: The caption setting command toggles on older devices
With the caption setting command, `toggle_captions` SHALL send media control command 13 with the
caption setting 4 (toggle), in the media control form of the connection. It SHALL send it also
when `captions_enabled` is `None`. The library SHALL NOT send media control command 12 by
itself: not at connect and not after a toggle.

#### Scenario: Legacy form
- **WHEN** the connection uses the legacy media control form, the device has `_sv` "550.1" and the caller calls `toggle_captions`
- **THEN** the device gets `_mcc` 13 with `_mcs` 4, and no `_mcc` 12

#### Scenario: Status form
- **WHEN** the connection uses the status form, the device has `_sv` "550.1" and the caller calls `toggle_captions`
- **THEN** the device gets `MediaControlCommand` with `MediaControlCommand` 13 and `MediaCaptionSetting` 4

#### Scenario: The caption state is not known on an older device
- **WHEN** the device has `_sv` "550.1", sent no `captionsEnabled`, and the caller calls `toggle_captions`
- **THEN** the device gets media control command 13 and the call returns `Ok`

### Requirement: Media control command 13 sets the caption setting
`companion::Client::media` SHALL send `MediaControl::SetCaptionSettings(setting)` as command 13,
with the setting as an integer in `MediaCaptionSetting` (status form) or in `_mcs` (legacy
form): `Unknown` 0, `Auto` 1, `AlwaysOn` 2, `ForcedOnly` 3 and `Toggle` 4. The answer SHALL be
dropped, as for the other commands.

#### Scenario: A setting from the caller
- **WHEN** the connection uses the legacy form and the caller calls `media(MediaControl::SetCaptionSettings(CaptionSetting::AlwaysOn))`
- **THEN** the device gets `_mcc` 13 with `_mcs` 2

### Requirement: toggle_captions fails as a request does
`toggle_captions` SHALL fail at once with `Error::Closed` when the connection is closed, before
it reads the caption state. Else it SHALL fail as every Companion request: `Error::QueueFull`
when the outbox is full, `Error::SendTimeout` or `Error::NoAnswer` at the time limit, and the
error of the device for an error answer. A call that failed SHALL NOT be sent again in the
other form.

#### Scenario: Closed connection without a caption state
- **WHEN** the connection has closed, the device never sent `captionsEnabled`, and the caller calls `toggle_captions`
- **THEN** the call fails with `Error::Closed`

#### Scenario: The device refuses the request
- **WHEN** the device answers `ToggleCaptions` with an error
- **THEN** `toggle_captions` returns that error and the device gets no media control command 13

#### Scenario: An older device refuses the command
- **WHEN** the device has `_sv` "550.1" and answers media control command 13 with an error
- **THEN** `toggle_captions` returns that error and the device gets no `ToggleCaptions`

#### Scenario: The device does not answer
- **WHEN** the device does not answer `ToggleCaptions` within the timeout
- **THEN** the call fails with `Error::NoAnswer("ToggleCaptions")` and counts as one silent timeout

### Requirement: The captions toggle does not change the now playing value
`toggle_captions` SHALL NOT change the now playing value by itself: `captions_enabled` SHALL
change only when the device sends a now playing event. Calls SHALL NOT be put in order: each
call reads the value and sends its own request, so two calls that run before the next now
playing event send the same state.

#### Scenario: The value follows the device
- **WHEN** captions are off, `toggle_captions` returns `Ok`, and the device then sends a now playing event with `captionsEnabled` true
- **THEN** `captions_enabled` is `Some(false)` until the event and `Some(true)` after it

#### Scenario: Two calls before the event
- **WHEN** captions are off and the caller calls `toggle_captions` two times before the device sends a now playing event
- **THEN** the device gets `ToggleCaptions` with `CaptionsEnabled` "YES" two times

### Requirement: Caption messages of the protocol crate
`ratv-companion` SHALL have the message `ToggleCaptions`, which writes the wanted state as
`CaptionsEnabled` "YES" or "NO"; the type `CaptionSetting` with the numbers 0 to 4; the command
`MediaControl::SetCaptionSettings` with the code 13; and the reader `has_toggle_captions` for a
`_systemInfo` answer. The reader SHALL return true or false for every message and SHALL NOT
panic.

#### Scenario: The wanted state is on
- **WHEN** a caller encodes `ToggleCaptions` with `enabled` true
- **THEN** the content is a dictionary with the one key `CaptionsEnabled` and the string "YES"

#### Scenario: An answer without a source version
- **WHEN** a caller gives `has_toggle_captions` a message without `_sv`
- **THEN** it returns true
