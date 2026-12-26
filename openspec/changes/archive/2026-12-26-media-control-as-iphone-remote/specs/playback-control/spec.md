# Spec Delta

## MODIFIED Requirements

### Requirement: Playback calls follow the app's command list
`next`, `previous`, `end_fast_forward` and `end_rewind` SHALL use MRP when the app's MRP command
list has the command or the list is not known. When the list lacks the command, they SHALL use the
Companion media control. When only one of the two protocols is open, they SHALL use the open one.
`end_fast_forward` and `end_rewind` SHALL check the list for the begin command of their direction
(`BeginFastForward` or `BeginRewind`) and send the end command.

#### Scenario: Command not listed
- **WHEN** both protocols are open and the app's command list does not have `NextTrack`
- **THEN** `next` sends the Companion media control command 3 and no MRP command

#### Scenario: Command listed
- **WHEN** both protocols are open and the app's command list has `NextTrack`
- **THEN** `next` sends the MRP command `NextTrack`

#### Scenario: End checks the begin command
- **WHEN** both protocols are open, the last `begin_fast_forward` started, and the app's list has `BeginFastForward` but not `EndFastForward`
- **THEN** `end_fast_forward` sends the MRP command `EndFastForward`

### Requirement: Other playback calls check their own rules first
`skip`, `begin_fast_forward` and `begin_rewind` SHALL follow the command list rule after their own
checks: `skip` can seek instead, and the begin calls can skip instead. `play` and `pause` SHALL
follow the command list rule only when the app lists the command or the list is not known. When the
list lacks `Play` or `Pause`, they SHALL NOT use the Companion media control. `play_pause` and
`stop` have their own rules below.

#### Scenario: Play not listed
- **WHEN** both protocols are open, the app's list has neither `Play` nor `TogglePlayPause`, and the device is paused
- **THEN** `play` presses the `PlayPause` key and sends no Companion media control command 1

### Requirement: Companion is used after a 404 while the list is unknown
When the command list is not known and the app answers an MRP playback command with handler
status 404, the call SHALL send the Companion media control for the same action if Companion is
open. For `play_pause`, that is the `PlayPause` key.

#### Scenario: App without a handler
- **WHEN** the list is not known, Companion is open, and the app answers MRP `Play` with handler status 404
- **THEN** `play` sends the Companion media control command 1

### Requirement: Skip forward or back
`skip(seconds)` SHALL send `SkipForward`, or `SkipBackward` for a negative value, with the amount as
a 32-bit float, or the Companion media control command 7 with the seconds. A value that is not
finite as a 32-bit float SHALL fail with `Error::InvalidArgument(Argument::Seconds)` and send
nothing. `mrp::Client::skip` SHALL check the value in the same way.

#### Scenario: Value too large
- **WHEN** the caller calls `skip(1e300)`
- **THEN** the call fails with `Error::InvalidArgument(Argument::Seconds)`

### Requirement: Companion media control
In the status form, `companion::Client::media` SHALL send the request `MediaControlCommand` with
the command code in the key `MediaControlCommand`:
`Play` 1, `Pause` 2, `NextTrack` 3, `PreviousTrack` 4, `GetVolume` 5, `SetVolume` 6 (value in
`MessageKeyVolume`), `SkipBy` 7 (value in `MessageKeySkipSeconds`),
`FastForwardBegin` 8, `FastForwardEnd` 9, `RewindBegin` 10, `RewindEnd` 11 and
`GetCaptionSettings` 12. The values SHALL be 64-bit floats. The legacy form is below.

#### Scenario: Next track
- **WHEN** the connection uses the status form and the caller calls `media(MediaControl::NextTrack)`
- **THEN** the device gets `MediaControlCommand` with `MediaControlCommand` 3

#### Scenario: Skip
- **WHEN** the connection uses the status form and the caller calls `media(MediaControl::SkipBy(10.0))`
- **THEN** the device gets `MediaControlCommand` with `MediaControlCommand` 7 and `MessageKeySkipSeconds` 10.0

### Requirement: The Companion media control checks its values
`companion::Client::media` SHALL fail with `Error::InvalidArgument` and send nothing for a `SkipBy`
value that is not finite and for a `SetVolume` value of NaN, in both media control forms. A
`SetVolume` value SHALL be limited as `volume-and-outputs` says. The message types `MediaControl`
and `MediaControlCommand` of `ratv-companion` SHALL send each value as is.

#### Scenario: Skip by NaN
- **WHEN** the connection uses the legacy form and the caller calls `media(MediaControl::SkipBy(f64::NAN))`
- **THEN** the call fails with `Error::InvalidArgument(Argument::Seconds)` and nothing is sent

#### Scenario: Skip by NaN in the status form
- **WHEN** the connection uses the status form and the caller calls `media(MediaControl::SkipBy(f64::NAN))`
- **THEN** the call fails with `Error::InvalidArgument(Argument::Seconds)` and nothing is sent

#### Scenario: The protocol crate sends the value as is
- **WHEN** a caller encodes `MediaControlCommand(MediaControl::SetVolume(2.0))` with `ratv-companion`
- **THEN** the message has `MessageKeyVolume` 2.0

## ADDED Requirements

### Requirement: The media control form is set at connect
A Companion connection SHALL use one of two media control forms. It SHALL use the status form
(`MediaControlCommand`, `MediaControlStatus`) when the device answers the
`FetchMediaControlStatus` of the connect without an error within the connect step limit, and
the legacy form (`_mcc`, `_iMC`) in every other case. An answer that comes after the connect
step limit SHALL be dropped and SHALL NOT change the form. The form SHALL NOT change while the
connection is open.

#### Scenario: A device that answers the fetch
- **WHEN** the device answers `FetchMediaControlStatus` at connect without an error and the caller calls `media(MediaControl::Play)`
- **THEN** the device gets `MediaControlCommand` with `MediaControlCommand` 1 and no `_mcc`

#### Scenario: A late answer to the fetch
- **WHEN** the device answers `FetchMediaControlStatus` with `MediaControlFlags` 0x0103 after the connect step limit, and the caller then calls `media(MediaControl::Play)`
- **THEN** the device gets `_mcc` 1, `media_controls` does not change, and no `Event::MediaControl` is sent for the answer

#### Scenario: A new connection
- **WHEN** a connection that used the legacy form is closed and the caller connects again to a device that now answers `FetchMediaControlStatus`
- **THEN** the new connection uses the status form

### Requirement: The legacy media control form
In the legacy form the connection SHALL register `_iMC`, and `media` SHALL send `_mcc` with the
same codes, the volume in `_vol` and the seconds in `_skpS`. The iPhone remote does the same
after an error answer to the fetch. The `_iMC` registration SHALL be sent when the form is set.
So the first flags can come after `connect` returned, as an `Event::MediaControl`, and
`media_controls` can be `None` right after `connect`.

#### Scenario: A device that does not know the fetch
- **WHEN** the device answers `FetchMediaControlStatus` with an error and the caller calls `media(MediaControl::NextTrack)`
- **THEN** the device gets an `_interest` event for `_iMC` during connect, and `_mcc` 3 for the call

#### Scenario: A device that does not answer the fetch
- **WHEN** the device never answers `FetchMediaControlStatus` and the caller calls `media(MediaControl::Pause)` after the connect
- **THEN** the device gets `_mcc` 2 and no `MediaControlCommand`

#### Scenario: The first flags in the legacy form
- **WHEN** the device never answers `FetchMediaControlStatus` and sends `_iMC` with `_mcF` 0x0003 after the `_iMC` registration
- **THEN** `media_controls` is `None` when `connect` returns, and it has `PLAY` and `PAUSE` set after the receivers of `events()` got the `Event::MediaControl`

### Requirement: A media control command has no fallback of its own
A media control command that fails SHALL return its error: a device error, or
`Error::NoAnswer` when the device does not answer in time, which counts toward
`max_silent_timeouts`. It SHALL NOT be sent again in the other form.

#### Scenario: A command fails in the status form
- **WHEN** the connection uses the status form and the device answers `MediaControlCommand` with an error
- **THEN** `media` returns that error and no `_mcc` is sent

#### Scenario: A command gets no answer in the status form
- **WHEN** the connection uses the status form and the device does not answer `MediaControlCommand`
- **THEN** `media` fails with `Error::NoAnswer` after the timeout and no `_mcc` is sent
