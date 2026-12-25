# Spec Delta

## MODIFIED Requirements

### Requirement: Media control flags
`media_controls` SHALL return the last flags of the device: `MediaControlFlags` of the
`FetchMediaControlStatus` answer or of a `MediaControlStatus` event, or `_mcF` of `_iMC` in the
legacy form (see `playback-control`). It SHALL be `None` until the device sent flags. The flags
are not zero while a player is in front, also when paused. With a paused app in the background
and the Home Screen in front, they can be 0 or not. So a value that is not zero does not mean
that a player is in front.

#### Scenario: Flags event
- **WHEN** the connection uses the legacy form and the device sends `_iMC` with `_mcF` 0x0003
- **THEN** `media_controls` has `PLAY` and `PAUSE` set

#### Scenario: Flags of the status event
- **WHEN** the connection uses the status form and the device sends `MediaControlStatus` with `MediaControlFlags` 0x0103
- **THEN** `media_controls` has `PLAY`, `PAUSE` and `VOLUME` set, and the receivers of `events()` get one `Event::MediaControl`

#### Scenario: A status event without flags
- **WHEN** the connection uses the status form and the device sends `MediaControlStatus` without `MediaControlFlags`
- **THEN** `media_controls` returns flags 0, as for an `_iMC` event without `_mcF`

#### Scenario: After the close
- **WHEN** `media_controls` has `PLAY` set and the connection is closed
- **THEN** `companion::Client::media_controls` still has `PLAY` set

## ADDED Requirements

### Requirement: Only the media control form in use gives flags
In the status form of media control, an `_iMC` event SHALL change no flags and SHALL give no
`Event::MediaControl`. In the legacy form, the same SHALL hold for a `MediaControlStatus` event.
So one change of the flags on the device gives one `Event::MediaControl`, also when the device
sends both events for it. The forms are in `playback-control`.

#### Scenario: Both events in the status form
- **WHEN** the connection uses the status form and the device sends `_iMC` with `_mcF` 0x0003 and then `MediaControlStatus` with `MediaControlFlags` 0x0103
- **THEN** `media_controls` has `PLAY`, `PAUSE` and `VOLUME` set, and the receivers of `events()` get one `Event::MediaControl`

#### Scenario: Both events in the legacy form
- **WHEN** the connection uses the legacy form and the device sends `MediaControlStatus` with `MediaControlFlags` 0x0103 and then `_iMC` with `_mcF` 0x0003
- **THEN** `media_controls` has `PLAY` and `PAUSE` set and `VOLUME` not set, and the receivers of `events()` get one `Event::MediaControl`

### Requirement: A fetch answer with flags counts as a flags event
An answer in time to `FetchMediaControlStatus` that has no error and has `MediaControlFlags`,
at connect and in `refresh`, SHALL set the flags and give one `Event::MediaControl` to the receivers of `events()`, as a
flags event does, also when the flags did not change. An answer without an error and without
`MediaControlFlags` SHALL change no flags and give no event. The answer to the fetch of
`refresh` SHALL be read as long as no newer flags fetch replaced it.

#### Scenario: The answer of a refresh
- **WHEN** the connection uses the status form, `media_controls` has `PLAY` set, and the device answers the `FetchMediaControlStatus` of `refresh` with `MediaControlFlags` 0x0001
- **THEN** `media_controls` still has `PLAY` set, and the receivers of `events()` get one `Event::MediaControl`

#### Scenario: An answer without flags
- **WHEN** the device answers `FetchMediaControlStatus` at connect without an error and without `MediaControlFlags`
- **THEN** `media_controls` returns `None`, no `Event::MediaControl` is sent, and the connection uses the status form

#### Scenario: An error answer in a refresh
- **WHEN** the connection uses the status form, `media_controls` has `PLAY` set, and the device answers the `FetchMediaControlStatus` of `refresh` with an error
- **THEN** `media_controls` still has `PLAY` set, no `Event::MediaControl` is sent, and the connection still uses the status form

### Requirement: Flags events before the media control form is set are ignored
Until the media control form of a connection is set, a `MediaControlStatus` event and an `_iMC`
event SHALL change no flags and SHALL give no `Event::MediaControl`. The form is set by the
answer to the `FetchMediaControlStatus` of the connect, or at the connect step limit; see
`playback-control`. The fetch answer, or the `_iMC` event that follows the legacy registration,
gives the present flags.

#### Scenario: A status event before the fetch answer
- **WHEN** the device sends `MediaControlStatus` with `MediaControlFlags` 0x0003 and then answers the `FetchMediaControlStatus` of the connect without an error and without `MediaControlFlags`
- **THEN** `media_controls` returns `None` when `connect` returns

#### Scenario: A legacy event before the fetch answer
- **WHEN** the device sends `_iMC` with `_mcF` 0x0003 and then answers the `FetchMediaControlStatus` of the connect with `MediaControlFlags` 0x0103
- **THEN** `media_controls` has `PLAY`, `PAUSE` and `VOLUME` set when `connect` returns

#### Scenario: A status event right after the fetch answer
- **WHEN** the device answers the `FetchMediaControlStatus` of the connect with `MediaControlFlags` 0x0003, sends `MediaControlStatus` with `MediaControlFlags` 0x0103 right after it, and answers the other start requests after that
- **THEN** `media_controls` has `PLAY`, `PAUSE` and `VOLUME` set when `connect` returns

### Requirement: The protocol crate reads the flags of both forms
In `ratv-companion`, `Event::parse` SHALL read a `MediaControlStatus` event as
`Event::MediaControl` with the flags of `MediaControlFlags`, as it reads `_iMC` with `_mcF`; a
missing flags key SHALL give flags 0 in both. `media_control_status` SHALL return the flags of
`MediaControlFlags` in the content of a message, an event or an answer, and `None` when the key
is missing or is not a number. The protocol crate SHALL NOT choose between the forms.

#### Scenario: A status event
- **WHEN** a caller parses a `MediaControlStatus` event with `MediaControlFlags` 0x0103
- **THEN** `Event::parse` returns `Event::MediaControl` with `PLAY`, `PAUSE` and `VOLUME` set

#### Scenario: An answer without flags
- **WHEN** a caller reads an answer with empty content with `media_control_status`
- **THEN** the result is `None`
