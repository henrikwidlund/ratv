# playback-control Specification

## Purpose

Lets a caller control playback in the app that plays on the Apple TV, and makes each call follow the
commands that this app says it supports, so a call does not do something else in the app. Also
lets a caller play a list of Apple Music catalog songs in the Music app, from a chosen song. Which
protocol each call needs, and the error without it, is in `apple-tv-handle`.

## Requirements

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

### Requirement: Calls wait for the command list after connect
Right after the MRP connect, each call that checks the command list SHALL first wait until the MRP
value has a command list that is not empty, at most until `ClientOptions::state_wait` after the end
of the MRP connect. `Duration::ZERO` SHALL never wait; the default is in `connection-lifecycle`. A
handle from `from_clients` SHALL count from the end of `mrp::Client::connect`.

#### Scenario: List arrives late
- **WHEN** a playback call is made 0.1 s after the MRP connect and the command list arrives 0.3 s after the connect
- **THEN** the call waits for the list and then checks it

#### Scenario: Old client
- **WHEN** `from_clients` gets an MRP client that connected 2 s ago and `state_wait` is 1 s
- **THEN** playback calls do not wait

### Requirement: A caller can wait for the command list
`AppleTv::wait_for_state` SHALL wait until the command list in `now_playing` is not empty, at most
until `state_wait` after the MRP connect. It SHALL return at once without open MRP or when that time
is over, and when the receiver closes. If MRP closes while Companion is open, it SHALL wait until
the time is over. The list can stay empty, for example when nothing plays.

#### Scenario: No MRP
- **WHEN** MRP is not open and the caller calls `wait_for_state`
- **THEN** the call returns at once

### Requirement: The calls check the MRP list
The playback calls SHALL check the command list of the MRP value. `now_playing` has the same list,
but it is empty when nothing plays after Home (see `merged-now-playing`). A caller should call
`wait_for_state` before it checks the list itself, so that the check and the call use the same list.
The calls of `mrp::Client` SHALL NOT wait for the list.

#### Scenario: Check before a call
- **WHEN** the caller calls `wait_for_state`, then checks `NowPlaying::accepts_rate(1.5)` on the MRP value, and then calls `set_playback_rate(1.5)`
- **THEN** the call uses the same list as the check

### Requirement: Companion is used after a 404 while the list is unknown
When the command list is not known and the app answers an MRP playback command with handler
status 404, the call SHALL send the Companion media control for the same action if Companion is
open. For `play_pause`, that is the `PlayPause` key.

#### Scenario: App without a handler
- **WHEN** the list is not known, Companion is open, and the app answers MRP `Play` with handler status 404
- **THEN** `play` sends the Companion media control command 1

### Requirement: Skip, fast forward and rewind check the list again after a 404
The list may arrive while a call waits for the answer. After a 404 while the list was not known,
`skip` SHALL check the list again and seek when the app now cannot skip but can seek. Otherwise it
SHALL use Companion when Companion is open, and else return the error. After any 404, also when the
list was known, `begin_fast_forward` and `begin_rewind` SHALL check the skip rule again and skip
when it applies.

#### Scenario: List arrives during a skip
- **WHEN** the list is not known, Companion is open, the app answers MRP `SkipForward` with handler status 404, and the list that arrived meanwhile has `SeekToPlaybackPosition` but not `SkipForward`, with the position at 100 s
- **THEN** `skip(30.0)` seeks to 130 s and sends no Companion media control

### Requirement: Play and pause without a listed command
When the app's list does not have `Play`, `play` SHALL send nothing if the device plays, and else
toggle. When the list does not have `Pause`, `pause` SHALL send nothing if the device is paused or
stopped, and else toggle. A toggle SHALL be the MRP command `TogglePlayPause` if the app lists it,
else the `PlayPause` key. The state SHALL be the merged state.

#### Scenario: Already playing
- **WHEN** the app's list does not have `Play` and the merged state is `Playing`
- **THEN** `play` returns `Ok` and sends nothing

### Requirement: Play/pause uses the listed command
Unless the key rule for nothing playing applies, `play_pause` SHALL send the MRP command
`TogglePlayPause` when the app lists it or the list is not known, and the Companion `PlayPause`
key when Companion is chosen. When the list lacks `TogglePlayPause`, it SHALL send MRP `Pause` if
the device plays and the app lists `Pause`, MRP `Play` if it does not play and the app lists
`Play`, and else the `PlayPause` key.

#### Scenario: Toggle not listed
- **WHEN** the app lists `Play` and `Pause` but not `TogglePlayPause`, and the device is paused
- **THEN** `play_pause` sends the MRP command `Play`

### Requirement: Play/pause in the screensaver wakes the device
When Companion is open and `last_power_state` is `Screensaver`, `play_pause` SHALL press `Menu` over
Companion and not toggle. It SHALL then wait as `wait_for_state` does, and call `play` if the state
is `Paused`. Otherwise it SHALL send only `Menu`, also when the device sends no now playing data;
when nothing plays, the wait lasts until the end of `state_wait`. From the start of the wake,
`last_power_state` SHALL read `Awake` until the device sends a state.

#### Scenario: Paused video in the screensaver
- **WHEN** the device shows the screensaver over a paused item and the caller calls `play_pause`
- **THEN** `Menu` is pressed, and after the state arrives, playback is resumed as `play` does

#### Scenario: Advertisement in the TV app
- **WHEN** the device shows the screensaver while the TV app plays an advertisement before a show, and the device sends no now playing data
- **THEN** `play_pause` only presses `Menu` and does not resume playback

#### Scenario: Calls at the same time
- **WHEN** two `play_pause` calls start at the same time in the screensaver
- **THEN** one presses `Menu` and the other toggles

### Requirement: A failed wake gives the screensaver state back
If `Menu` fails, or the future of `play_pause` is dropped before `Menu` is answered,
`last_power_state` SHALL be `Screensaver` again, unless the device sent a state since. Then a later
call SHALL press `Menu` again. If the device sent the screensaver state again during the failed
wake, a later call SHALL also press `Menu` again.

#### Scenario: Menu fails
- **WHEN** the `Menu` press of a wake fails and the device sent no state
- **THEN** `last_power_state` is `Screensaver` and the next `play_pause` presses `Menu`

### Requirement: Stop falls back to pause
`stop` SHALL send the MRP command `Stop`; Companion has no stop command. When the app's list lacks
`Stop`, it SHALL call `pause` instead. When the list was not known, the app answered with handler
status 404, and the list that arrived meanwhile lacks `Stop`, it SHALL also call `pause`.

#### Scenario: Stop not listed
- **WHEN** the app's list does not have `Stop`
- **THEN** `stop` pauses as `pause` does

### Requirement: Seek needs a finite position
`seek(position)` SHALL send the MRP command `SeekToPlaybackPosition` with the position in seconds. A
position that is not finite SHALL fail with `Error::InvalidArgument(Argument::Position)` and send
nothing. `mrp::Client::seek` SHALL check the position in the same way.

#### Scenario: NaN position
- **WHEN** the caller calls `seek(f64::NAN)`
- **THEN** the call fails with `Error::InvalidArgument(Argument::Position)` and nothing is sent

### Requirement: Skip forward or back
`skip(seconds)` SHALL send `SkipForward`, or `SkipBackward` for a negative value, with the amount as
a 32-bit float, or the Companion media control command 7 with the seconds. A value that is not
finite as a 32-bit float SHALL fail with `Error::InvalidArgument(Argument::Seconds)` and send
nothing. `mrp::Client::skip` SHALL check the value in the same way.

#### Scenario: Value too large
- **WHEN** the caller calls `skip(1e300)`
- **THEN** the call fails with `Error::InvalidArgument(Argument::Seconds)`

### Requirement: Skip seeks when the app cannot skip
When the app's list lacks the skip command but has `SeekToPlaybackPosition`, and the position is
known, `skip` SHALL seek to the position plus the seconds, at least 0.

#### Scenario: App only seeks
- **WHEN** the app lists `SeekToPlaybackPosition` but not `SkipForward`, and the position is 100 s
- **THEN** `skip(30.0)` seeks to 130 s

### Requirement: Fast forward and rewind skip for some apps
`begin_fast_forward` and `begin_rewind` SHALL skip instead when the app lists the skip command of
that direction and either lacks the begin command or is in `ClientOptions::skip_only_apps`. The
default list is in `connection-lifecycle`. The skip SHALL use the app's skip interval of that
direction, see `mrp-now-playing`.

#### Scenario: App in the list
- **WHEN** the app `com.disney.disneyplus` lists `BeginFastForward` and `SkipForward` with an interval of 15 s
- **THEN** `begin_fast_forward` skips 15 s forward and sends no `BeginFastForward`

#### Scenario: App that scrubs
- **WHEN** an app not in the list lists `BeginRewind`
- **THEN** `begin_rewind` sends `BeginRewind`

### Requirement: End of fast forward and rewind matches the begin
`end_fast_forward` and `end_rewind` SHALL return `Ok` and send nothing when the last begin of that
direction skipped, also when the connection closed since. After a begin that started, they SHALL
send the end command. When the last begin is not known, they SHALL check the skip rule again and
send the end command only if it does not apply.

#### Scenario: Begin skipped
- **WHEN** `begin_fast_forward` skipped and then the caller calls `end_fast_forward`
- **THEN** the call returns `Ok` and sends nothing

### Requirement: Clones of a handle share the last begin
The state of the last begin SHALL be shared by all clones of a handle, so an end call on one clone
acts on the begin of another clone. A handle from `connect_missing` SHALL keep this state, unless it
opened a new MRP connection. A caller should not call the begin and the end of one direction at the
same time.

#### Scenario: End on a clone
- **WHEN** `begin_rewind` skipped on a handle and the caller calls `end_rewind` on a clone of that handle
- **THEN** the call returns `Ok` and sends nothing

### Requirement: Shuffle and repeat need a listed command
`set_shuffle`, `set_repeat`, `cycle_shuffle` and `cycle_repeat` SHALL fail with `Error::NotListed`
with the command and send nothing when the app sent a command list without the command of the call:
`ChangeShuffleMode`, `ChangeRepeatMode`, `AdvanceShuffleMode` or `AdvanceRepeatMode`. Without a
command list, they SHALL send the command. `mrp::Client::set_shuffle` and `set_repeat` SHALL send
the command without a check.

#### Scenario: Repeat not listed
- **WHEN** the app's list does not have `ChangeRepeatMode`
- **THEN** `set_repeat` fails with `Error::NotListed(Command::ChangeRepeatMode)` and nothing is sent

### Requirement: The MRP client checks the rate in the same way
`mrp::Client::set_playback_rate` SHALL follow the rules of `set_playback_rate`. On a closed
connection it SHALL fail with `Error::Closed` after the argument check, not with `Error::NotListed`
from the last list.

#### Scenario: Closed connection
- **WHEN** the MRP connection has closed and its last list does not accept the rate 1.5
- **THEN** `mrp::Client::set_playback_rate(1.5)` fails with `Error::Closed`

### Requirement: Chapter calls use the command or a seek
`next_chapter` and `previous_chapter` SHALL send the chapter command when the app lists it, else
seek to a chapter start, as the chapter jump of `mrp-now-playing` gives for the MRP value. They
SHALL fail with `Error::NoChapter` when there is no jump, and with `Error::Closed` when MRP is
closed. A check on `AppleTv::now_playing` can differ from the MRP value: its position can change a
bit sooner, and it is empty when nothing plays after Home.

#### Scenario: Chapters without the command
- **WHEN** the app does not list `NextChapter`, the chapters start at 0, 60 and 120 s, and the position is 70 s
- **THEN** `next_chapter` seeks to 120 s

### Requirement: Language calls
`enable_language` and `disable_language` SHALL send `EnableLanguageOption` or
`DisableLanguageOption` with the option. `disable_subtitles` SHALL turn off the current subtitle
option when it is known and not automatic, and else send `DisableLanguageOption` with only the
subtitle type.

#### Scenario: Automatic subtitles
- **WHEN** the current subtitle option is automatic and the caller calls `disable_subtitles`
- **THEN** the device gets `DisableLanguageOption` with only the subtitle type

### Requirement: Rating, like and dislike
`set_rating` SHALL send `RateTrack` with the rating, and a rating that is not finite SHALL fail with
`Error::InvalidArgument(Argument::Rating)`. `set_liked` and `set_disliked` SHALL send `LikeTrack` or
`DislikeTrack`, with the option `negative` set to remove the like or dislike.

#### Scenario: Remove a like
- **WHEN** the caller calls `set_liked(false)`
- **THEN** the device gets `LikeTrack` with `negative` true

### Requirement: Play an item of the queue
`play_queue_item(index)` SHALL send `PlayItemInPlaybackQueue` with the queue offset `index + 1`,
limited to the largest 32-bit integer.

#### Scenario: First item of the queue
- **WHEN** the caller calls `play_queue_item(0)`
- **THEN** the device gets `PlayItemInPlaybackQueue` with offset 1

### Requirement: MRP command results become errors
An MRP playback command SHALL wait for the device's answer. An answer with a send error or a handler
status that is not 0 SHALL fail with `Error::CommandFailed` with both values. An answer without a
command result SHALL count as success.

#### Scenario: Command refused
- **WHEN** a caller calls `mrp::Client::command(Command::Pause)` and the app answers with handler status 404
- **THEN** the call fails with `Error::CommandFailed` with `handler_status` 404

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

### Requirement: MRP command messages do not check values
The `ratv-mrp` command builders `seek`, `skip`, `playback_rate` and `rate_track` SHALL NOT check the
value, so a caller should check the value first; `seek`, `playback_rate` and `rate_track` SHALL put
it into the message as is. `command` SHALL build a command without options. `skip` SHALL build
`SkipBackward` for a negative value and `SkipForward` else, also for NaN, with the absolute value as
the interval.

#### Scenario: Skip back
- **WHEN** a caller builds `skip(-10.0)`
- **THEN** the message has the command `SkipBackward` with the interval 10.0

### Requirement: MRP command messages with options
`like_track` and `dislike_track` of `ratv-mrp` SHALL set the option `negative` to remove the like or
dislike. `disable_subtitles` SHALL build `DisableLanguageOption` with only the subtitle type; the
device may then show another subtitle. `play_queue_offset` SHALL build the queue offset, where 1 is
the next item, and no content item id, because Music rejects the content item id.

#### Scenario: Next queue item
- **WHEN** a caller builds `play_queue_offset(1)`
- **THEN** the message has the command `PlayItemInPlaybackQueue` with the queue offset 1 and no content item id

### Requirement: Skip seeks while paused
By default (`ClientOptions::seek_skips_while_paused`), while the item is paused, its position is
known, MRP is open and the app lists `SeekToPlaybackPosition`, `skip` SHALL seek to the position
plus the seconds, at least 0 and at most the length when it is known and above 0. Apps in
`skip_only_apps` SHALL keep the skip. With the option off, `skip` SHALL act as while playing.
This rule SHALL come before the other rules of `skip`.

#### Scenario: One skip while paused
- **WHEN** the item is paused at 100 s and the caller calls `skip(10.0)`
- **THEN** the library seeks to 110 s and sends no skip command

#### Scenario: Option off
- **WHEN** the option is off, the item is paused at 100 s and the caller calls `skip(-10.0)`
- **THEN** the library sends `SkipBackward` and no seek

### Requirement: Fast skips while paused build on the last seek
A skip while paused that comes shortly after the last seek of `skip`, `seek` or a chapter call
that seeks, while the reported position has not left the range of these seeks, SHALL build on the
target of the last seek. A seek that fails or is canceled, a key or touch call, a playback call
that can move the position, except a chapter call that seeks, a new item and a skip or seek while
not paused SHALL end this, so the next skip starts from the report.

#### Scenario: Three fast skips
- **WHEN** the item is paused at 100 s and the caller calls `skip(10.0)` three times in a row
- **THEN** the library seeks to 110 s, 120 s and 130 s

#### Scenario: Play between skips
- **WHEN** the item is paused at 100 s and stays paused, and the caller calls `skip(10.0)`, `play`
  and `skip(10.0)`
- **THEN** both skips seek from the reported position

### Requirement: Clones share the seeks of skips while paused
The clones of a handle SHALL share what a skip while paused builds on. A handle from
`connect_missing` with a new MRP connection SHALL start without it.

#### Scenario: Skip on a clone
- **WHEN** the item is paused at 100 s and the caller calls `skip(10.0)` on a handle and right
  after it on a clone of the handle
- **THEN** the library seeks to 110 s and 120 s

### Requirement: A chapter seek while paused starts the chain of skips
When `next_chapter` or `previous_chapter` seeks to a chapter start, it SHALL act as `seek`: a skip
while paused that comes shortly after it SHALL build on the chapter start, as in "Fast skips while
paused build on the last seek". A chapter call that sends the chapter command SHALL end the chain,
so the next skip starts from the report.

#### Scenario: Skip after a chapter seek
- **WHEN** the item is paused at 100 s, the chapters start at 0, 60 and 120 s, the app does not
  list `PreviousChapter`, and the caller calls `previous_chapter` and right after it `skip(10.0)`
- **THEN** the library seeks to 60 s and then to 70 s

#### Scenario: Skip after a chapter command
- **WHEN** the item is paused at 100 s, the app lists `NextChapter`, the reported position stays
  100 s, and the caller calls `skip(10.0)`, `next_chapter` and `skip(10.0)` right after each other
- **THEN** the library seeks to 110 s, sends `NextChapter` and seeks to 110 s again

### Requirement: MRP commands carry a command id and send options
Each playback command that the MRP client sends SHALL carry the option `commandID` with a new
UUID in upper case and the option `sendOptions` with the value 0, written as a field, except the
two queue commands of `play_apple_music_songs`, which SHALL carry `sendOptions` 1. The options
of the value of a command (for example the position of a seek) SHALL be sent with them. The
command SHALL NOT carry `senderID`. A message that a caller sends with `request` or `send` SHALL
be sent as given.

#### Scenario: Play
- **WHEN** a caller calls `mrp::Client::command(Command::Play)`
- **THEN** the device gets `Play` with a `commandID`, a `sendOptions` field with the value 0 and no `senderID`

#### Scenario: Seek
- **WHEN** a caller calls `seek(30.0)`
- **THEN** the device gets the playback position 30.0, a `commandID` and `sendOptions` 0

#### Scenario: Two commands
- **WHEN** a caller sends `Play` two times
- **THEN** the two messages have different `commandID` values

#### Scenario: An own command message
- **WHEN** a caller sends a `SendCommandMessage` without options with `request`
- **THEN** the device gets it without options and without a player path

### Requirement: MRP commands name the active player
Each playback command that the MRP client sends SHALL carry the player path of the active
player, as `mrp-now-playing` defines it ("The player path names the active player as the device
named it"). When that path does not exist, the command SHALL carry no player path. The commands
of `play_apple_music_songs` SHALL name the Music app instead.

#### Scenario: An app plays
- **WHEN** the device is named `TV`, it sent a client with bundle identifier `com.apple.TVMusic`, process id 42 and display name `Music` and a player `player-1`, and a caller calls `pause`
- **THEN** the device gets `Pause` with an origin of type 2 and display name `TV`, a client with that bundle identifier, process id and display name, and a player with the identifier `player-1`

#### Scenario: Nothing plays
- **WHEN** the device named no app and a caller calls `mrp::Client::command(Command::Play)`
- **THEN** the device gets `Play` without a player path

#### Scenario: The active app changes
- **WHEN** the device names another active app, the now playing value shows it, and a caller then sends a command
- **THEN** the client of the player path is the client of the new app

### Requirement: The protocol crate builds the command options
`resolve_command` of `ratv-mrp` SHALL set `commandID` to the given text and `sendOptions` to 0,
each only where it is not set, and SHALL keep every other option.

#### Scenario: A set command id is kept
- **WHEN** `resolve_command` gets a command whose `commandID` is `mine` and whose `sendOptions` is 1
- **THEN** both values stay

#### Scenario: Seek keeps its position
- **WHEN** `resolve_command` gets the command of `seek(30.0)`
- **THEN** the playback position is 30.0, and `commandID` and `sendOptions` 0 are set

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

### Requirement: Play/pause presses the key when nothing plays
With `ClientOptions::play_pause_key_when_nothing_plays` on, `play_pause` SHALL press the
`PlayPause` key and send no MRP playback command when MRP is open, MRP has sent its first now
playing value, and that value has no playback state, no title and an empty command list. The
screensaver rule SHALL come first. In every other case, and with the option off (the default),
`play_pause` SHALL follow its other rules.

#### Scenario: Nothing plays
- **WHEN** the option is on, both protocols are open, the MRP now playing value is empty and the caller calls `play_pause`
- **THEN** the library presses the `PlayPause` key over Companion and sends no MRP command `TogglePlayPause`

#### Scenario: App named but no item
- **WHEN** the option is on and the MRP value names an app but has no state, no title and an empty command list
- **THEN** `play_pause` presses the `PlayPause` key

#### Scenario: Item present
- **WHEN** the option is on and the MRP value has a playing item whose app lists `Pause` but not `TogglePlayPause`
- **THEN** `play_pause` sends the MRP command `Pause` and presses no key

#### Scenario: Option off
- **WHEN** the option is off, the MRP now playing value is empty and the caller calls `play_pause`
- **THEN** the library sends the MRP command `TogglePlayPause` and presses no key

#### Scenario: No value from MRP yet
- **WHEN** the option is on, MRP is open but has sent no now playing value, and the caller calls `play_pause` after the wait for the command list
- **THEN** the library sends the MRP command `TogglePlayPause` and presses no key

### Requirement: Only a listed playback rate is sent
For `set_playback_rate(rate)`, a rate that is not finite SHALL fail with
`Error::InvalidArgument(Argument::Rate)`. A rate that the app does not accept SHALL fail with
`Error::NotListed(Command::ChangePlaybackRate)`, also without a command list. Neither SHALL be sent.
Otherwise the call SHALL send the listed rate that `mrp-now-playing` gives for the rate. A caller
should use `play` to get back to normal speed after fast forward or rewind.

#### Scenario: Fast forward rates only
- **WHEN** the app lists `ChangePlaybackRate` with only the rates 8.0 and 24.0, and the caller asks for 1.5
- **THEN** the call fails with `Error::NotListed(Command::ChangePlaybackRate)` and nothing is sent

### Requirement: AppleMusicSongs names the songs, the album and the start index
`play_apple_music_songs` SHALL take an `AppleMusicSongs` value with the public fields `songs`
(the Apple Music catalog song ids, in play order), `album` (the album id of the songs, if any)
and `start` (the index of the song to start with). `AppleMusicSongs::new(songs)` SHALL give a
value with no album and `start` 0. The type SHALL be `#[non_exhaustive]`.

#### Scenario: A new value
- **WHEN** a caller makes `AppleMusicSongs::new` with three song ids
- **THEN** `songs` holds the three ids, `album` is `None` and `start` is 0

### Requirement: Apple Music songs replace the queue of the Music app
`play_apple_music_songs` SHALL send `PrepareForSetQueue` and then
`SetPlaybackQueue` with the queue data of the songs. Each of the two commands SHALL carry a new
`commandID`, `sendOptions` 1 and a player path that holds only a client with the bundle
identifier `com.apple.TVMusic`. Each command SHALL be sent after the answer of the command
before it. With `start` 0 the queue data SHALL ask the device to start playback, and no other
command SHALL be sent.

#### Scenario: An album from its first song
- **WHEN** a caller calls `play_apple_music_songs` with 12 song ids, an album id and the `start` 0
- **THEN** the device gets `PrepareForSetQueue` and then `SetPlaybackQueue`, each with a new `commandID`, `sendOptions` 1 and the Music player path, and no other command

#### Scenario: Another app is the active app
- **WHEN** the device named another app as the active app and a caller calls `play_apple_music_songs`
- **THEN** the player path of each command holds only the client `com.apple.TVMusic`

### Requirement: The queue data names the songs in the order of the caller
The queue data SHALL be a binary property list with `PQty` 7, `PQci`
`com.apple.music.playbackqueue.tracklist`, `PQfn` `library`, `PQri` 0, `PQip` (true to start
playback) and `PQcd`, the track list. The track list SHALL hold one entry for each song id, in
the order of the caller, and the album id when the caller gave one. It SHALL hold no account,
no device id and no token.

#### Scenario: Two songs with an album
- **WHEN** a caller plays the songs 11 and 12 with the album 10
- **THEN** the track list names the album 10 and the songs 11 and 12, in this order

#### Scenario: No album
- **WHEN** a caller plays one song with no album id
- **THEN** the track list has one song entry and no album entry

### Requirement: A start index above 0 moves to the song and plays
With `start` above 0, `play_apple_music_songs` SHALL send the full song list with `PQip` false,
then `PlayItemInPlaybackQueue` moves whose queue offsets add up to `start`, then `Play`. Each
move SHALL have the queue offset 50, and the last one the rest when `start` is not a multiple
of 50. Each of these later commands SHALL carry a new `commandID`, `sendOptions` 0 and the
Music player path, and each SHALL be sent after the answer of the command before it.

#### Scenario: A start song that needs two moves
- **WHEN** a caller calls `play_apple_music_songs` with 100 songs and `start` 60
- **THEN** the device gets `PlayItemInPlaybackQueue` with the queue offset 50, then with the queue offset 10, then `Play`

#### Scenario: A start index that is a multiple of 50
- **WHEN** a caller calls `play_apple_music_songs` with 200 songs and `start` 100
- **THEN** the device gets two `PlayItemInPlaybackQueue` with the queue offset 50, then `Play`

#### Scenario: Start at the sixth song
- **WHEN** a caller calls `play_apple_music_songs` with 12 songs and `start` 5
- **THEN** the device gets `PrepareForSetQueue`, `SetPlaybackQueue` with all 12 songs and `PQip` false, `PlayItemInPlaybackQueue` with the queue offset 5 and `Play`, in this order, each with its own `commandID`

#### Scenario: Another app is the active app, with a start index
- **WHEN** the device named another app as the active app and a caller calls `play_apple_music_songs` with `start` 2
- **THEN** `PlayItemInPlaybackQueue` and `Play` each carry `sendOptions` 0 and a player path that holds only the client `com.apple.TVMusic`

### Requirement: The song list and the start index are checked before anything is sent
`play_apple_music_songs` SHALL fail with `Error::InvalidArgument(Argument::Songs)` when the
song list is empty or has more than `MAX_QUEUE_SONGS` (500) songs, and with
`Error::InvalidArgument(Argument::StartIndex)` when `start` is not below the number of songs.
The song list SHALL be checked first. Nothing SHALL be sent then. The song ids and the album id
SHALL NOT be checked.

#### Scenario: Empty list
- **WHEN** a caller calls `play_apple_music_songs` with no songs
- **THEN** the call fails with `Error::InvalidArgument(Argument::Songs)` and the device gets no command

#### Scenario: Too many songs
- **WHEN** a caller calls `play_apple_music_songs` with 501 songs
- **THEN** the call fails with `Error::InvalidArgument(Argument::Songs)` and the device gets no command

#### Scenario: Start index after the last song
- **WHEN** a caller calls `play_apple_music_songs` with 3 songs and `start` 3
- **THEN** the call fails with `Error::InvalidArgument(Argument::StartIndex)` and the device gets no command

#### Scenario: Too many songs and a start index that is not valid
- **WHEN** a caller calls `play_apple_music_songs` with 501 songs and `start` 600
- **THEN** the call fails with `Error::InvalidArgument(Argument::Songs)`

#### Scenario: The largest list from its last song
- **WHEN** a caller calls `play_apple_music_songs` with 500 songs and `start` 499
- **THEN** the device gets `SetPlaybackQueue` with all 500 songs, then 9 moves with the queue offset 50 and one with the queue offset 49, then `Play`

### Requirement: The commands of play_apple_music_songs read the nested send error
For each command of `play_apple_music_songs`, an answer whose `commandResult` field has a send
error that is not 0 SHALL count as failed, also when its own send error and handler status are
0. The call SHALL then fail with `Error::CommandFailed` with the handler status of the answer
and, when the answer has no send error of its own, the nested value in `send_error`, unless
"A refused move is sent again" applies. The other playback calls SHALL keep "MRP command
results become errors".

#### Scenario: A nested error on the queue command
- **WHEN** the device answers `SetPlaybackQueue` with send error 0, handler status 0 and the nested send error 10
- **THEN** the call fails with `Error::CommandFailed` with `send_error` 10

#### Scenario: An answer with its own send error and a nested one
- **WHEN** the device answers `SetPlaybackQueue` with send error 1 and the nested send error 7
- **THEN** the call fails with `Error::CommandFailed` with `send_error` 1

#### Scenario: Another playback call
- **WHEN** the device answers the `Pause` of `mrp::Client::command` with send error 0, handler status 0 and the nested send error 7
- **THEN** the call returns `Ok`

### Requirement: Moves are 300 ms apart
`play_apple_music_songs` SHALL send its first `PlayItemInPlaybackQueue` right after the answer
of `SetPlaybackQueue`. Before each later `PlayItemInPlaybackQueue` of the same call, also one
that is sent again, it SHALL wait 300 ms after the answer of the one before. It SHALL NOT wait
before `Play`.

#### Scenario: Two moves
- **WHEN** a caller gives `start` 60
- **THEN** the move with the queue offset 10 is sent 300 ms after the answer of the move with the queue offset 50, and `Play` right after the answer of the second move

#### Scenario: One move
- **WHEN** a caller gives `start` 5 and the device takes the move
- **THEN** the call does not wait between its commands

### Requirement: A refused move is sent again
When the answer to a `PlayItemInPlaybackQueue` move of `play_apple_music_songs` has send error
0, handler status 0 and the nested send error 7 (`InvalidOptions`), the call SHALL send the same move again with a new
`commandID`, after the wait of "Moves are 300 ms apart". It SHALL do so at most 10 times in
one call. After that, a refused move SHALL fail the call with `Error::CommandFailed` with
`send_error` 7, and `Play` SHALL NOT be sent. A move with another error SHALL NOT be sent
again.

#### Scenario: The move works at the second try
- **WHEN** a caller gives `start` 3 and the device refuses the first move with the nested send error 7
- **THEN** the device gets the move with the queue offset 3 a second time with a new `commandID`, 300 ms after the refused answer, then `Play`, and the call returns `Ok`

#### Scenario: A move fails with another nested error
- **WHEN** a caller gives `start` 3 and the device answers the move with the nested send error 10
- **THEN** the move is not sent again, and the call fails with `Error::CommandFailed` with `send_error` 10

#### Scenario: The nested send error 7 with a handler status
- **WHEN** a caller gives `start` 3 and the device answers the move with handler status 2 and the nested send error 7
- **THEN** the move is not sent again, and the call fails with `Error::CommandFailed` with `send_error` 7 and `handler_status` 2

#### Scenario: The move is always refused
- **WHEN** a caller gives `start` 3 and the device refuses each move with the nested send error 7
- **THEN** the device gets the move 11 times and no `Play`, and the call fails with `Error::CommandFailed` with `send_error` 7

#### Scenario: Refused moves of two steps share the limit
- **WHEN** a caller gives `start` 60 and the device refuses the first move 6 times and the second move 5 times
- **THEN** the call fails with `Error::CommandFailed` with `send_error` 7 after the 10th extra try

### Requirement: A failed step ends play_apple_music_songs
Each command of `play_apple_music_songs` SHALL follow "MRP command results become errors". When
a command fails, the call SHALL fail with that error and SHALL send no later command, except for
a refused move that is sent again. The call SHALL NOT undo a queue that the device has set.

#### Scenario: A song id that the device refuses
- **WHEN** the device answers `SetPlaybackQueue` with handler status 2
- **THEN** the call fails with `Error::CommandFailed` with `handler_status` 2, and the device gets no `PlayItemInPlaybackQueue` and no `Play`

#### Scenario: The prepare command fails
- **WHEN** the device answers `PrepareForSetQueue` with a send error
- **THEN** the call fails with `Error::CommandFailed`, and the device gets no `SetPlaybackQueue`

#### Scenario: The move to the start song fails
- **WHEN** a caller gives `start` 2 and the device answers `PlayItemInPlaybackQueue` with handler status 404
- **THEN** the call fails with `Error::CommandFailed` with `handler_status` 404, and the device gets no `Play`

#### Scenario: The play command fails
- **WHEN** a caller gives `start` 2 and the device answers `Play` with a send error
- **THEN** the call fails with `Error::CommandFailed`

### Requirement: The protocol crate builds the Music queue commands
`prepare_for_set_queue` of `ratv-mrp` SHALL build `PrepareForSetQueue`, and `set_music_queue`
SHALL build `SetPlaybackQueue` with the queue data of the given songs, album and `PQip` value.
Both SHALL set `sendOptions` 1 and the Music player path and SHALL set no `commandID`.
`for_music` SHALL set the Music player path of a command. The builders SHALL NOT check their
values.

#### Scenario: Set queue message
- **WHEN** a caller builds `set_music_queue` with the song 11, no album and `PQip` true
- **THEN** the message has the command `SetPlaybackQueue`, `sendOptions` 1, a player path with only the client `com.apple.TVMusic`, and queue data with `PQip` true and one song entry

#### Scenario: Prepare message
- **WHEN** a caller builds `prepare_for_set_queue`
- **THEN** the message has the command `PrepareForSetQueue`, `sendOptions` 1, a player path with only the client `com.apple.TVMusic`, no `commandID` and no other option

#### Scenario: A command for the Music app
- **WHEN** a caller passes the `Play` command with the player path of another app to `for_music`
- **THEN** the player path of the message holds only the client `com.apple.TVMusic`

#### Scenario: An empty list is built
- **WHEN** a caller builds `set_music_queue` with no songs
- **THEN** the message is built with a track list that has no song entry
