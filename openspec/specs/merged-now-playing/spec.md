# merged-now-playing Specification

## Purpose

Gives a caller of `AppleTv` one now playing value that combines MRP and Companion: the data of
MRP, the faster state changes, artwork image and subtitle flag of Companion, an empty value when
nothing plays, and a flag that says when the value holds data from the device.

## Requirements

### Requirement: MRP data is the base of the merged value
With MRP and Companion connected, `AppleTv::now_playing` SHALL hold the MRP value, with the
fields of the next requirements set from Companion. Fields that only MRP has (for example
artist, album, languages, chapters, commands) SHALL come from MRP while MRP is the base and the
value is not empty.

#### Scenario: Both protocols name the same item
- **WHEN** MRP reports the title `Nocturne` with an artist, and Companion reports the title `Nocturne`
- **THEN** the merged value has the title and artist of MRP

### Requirement: Companion gives the image and subtitle flag for the same item
When Companion and MRP report the same title, the merged value SHALL take `artwork_data` and
`captions_enabled` from Companion. When the titles differ, these fields SHALL come from the MRP
value, which does not set them.

#### Scenario: Same item
- **WHEN** both report the title `Nocturne` and Companion has an image and subtitles on
- **THEN** `artwork_data` is the Companion image and `captions_enabled` is true

#### Scenario: Other item
- **WHEN** Companion reports another title than MRP
- **THEN** `artwork_data` and `captions_enabled` are `None`

### Requirement: The protocol that changed it last gives state, rate and position
For the same item, the merged state and rate SHALL come from Companion when Companion changed
its state or rate after MRP last changed its state, rate or app, else from MRP. The position
(`elapsed` and `elapsed_timestamp`) SHALL follow the same rule for the position values. Duration
SHALL come from MRP.

#### Scenario: Pause seen first by Companion
- **WHEN** both report Playing for the same item and Companion then reports Paused
- **THEN** the merged state is `Paused` before MRP reports the pause

#### Scenario: Later MRP change
- **WHEN** Companion reported Paused and MRP then reports Playing for the same item
- **THEN** the merged state is `Playing`

### Requirement: A rate change keeps the shown position
When the merged rate changes without a new position from either protocol, the merged position
SHALL be fixed at the position that was shown at the change, with the time of the change as its
timestamp. A new position from either protocol SHALL end this.

#### Scenario: Pause without a new position
- **WHEN** the item plays at elapsed 10, 5 s pass, and the rate changes to 0 with no new position
- **THEN** the merged position is 15 and does not move

### Requirement: The value is empty when nothing plays after Home
With both protocols and after MRP sent its first value, the merged value SHALL equal
`NowPlaying::default()` when all of these hold: MRP has no title; Companion reports Stopped, or
has no state and no title and counts as seen (see "Companion with no state and no title"); and
no new MRP app plays (see "A new app after Home is shown when it plays"). This SHALL hold also
when MRP still names an app or keeps parts of an item, unless a new app plays.

#### Scenario: Home after playback
- **WHEN** the user goes to the Home Screen, Companion reports Stopped, and MRP keeps the app with no title
- **THEN** the merged value equals `NowPlaying::default()`

#### Scenario: MRP keeps parts of an item
- **WHEN** Companion reports Stopped, and MRP names the app with no title but keeps the artist of the old item
- **THEN** the merged value equals `NowPlaying::default()`

### Requirement: The value is not empty while an item is reported
With both protocols, the merged value SHALL NOT be empty when MRP has not sent its first value,
when MRP has a title, when Companion reports a state other than Stopped, when Companion has a
title but no state, or when Companion has no state and no title and does not count as seen. The
value then holds the MRP data with the merged fields, or the Companion data before the first MRP
value.

#### Scenario: MRP first value not sent
- **WHEN** Companion reports Stopped and MRP has not sent its first value
- **THEN** the merged value holds the Companion data and is not `NowPlaying::default()`

#### Scenario: MRP has a title
- **WHEN** Companion reports Stopped and MRP reports a paused item with a title
- **THEN** the merged value has that MRP title

#### Scenario: Companion reports an item that is not stopped
- **WHEN** Companion reports Paused with another title, and MRP names an app with no title that does not play
- **THEN** the merged value shows the MRP app

#### Scenario: Companion title without a state
- **WHEN** Companion reports a title and no state, and MRP names an app with no title and no state
- **THEN** the merged value shows the MRP app

#### Scenario: Companion not seen
- **WHEN** the fetch at connect got no answer, no Companion event came, and MRP names a paused app with no title
- **THEN** the merged value shows the MRP app

### Requirement: Companion with no state and no title
A Companion value with no state and no title SHALL count for an empty value only when Companion
counts as seen: it sent a state or a title before, its value was known when the handle was made,
or its first known value came later. The Companion client keeps its last state (see
`companion-now-playing`), so after a state only Stopped counts.

#### Scenario: Title gone without a state
- **WHEN** Companion sent a title and no state, then sends metadata without a title, and MRP keeps the app with no title
- **THEN** the merged value equals `NowPlaying::default()`

### Requirement: Companion counts as seen when its value becomes known
With MRP, Companion SHALL count as seen when the handle is made and the Companion value is known
(see "Companion data is known after the fetch or the first event"). Else it SHALL count as seen at
the first Companion change: the first now playing event that can be read, after the fetch at connect
got no answer, got an error answer, or came after an event that could not be read. Each of these
SHALL also count as a Companion change when the new-app rule asks which side is newer.

#### Scenario: Late first Companion value without a state
- **WHEN** the fetch at connect got no answer, the first Companion event that can be read has no state and no title, and MRP keeps a playing app with no title that it named before
- **THEN** the merged value equals `NowPlaying::default()`

#### Scenario: Error answer at connect
- **WHEN** the fetch at connect got an error answer, the first Companion event that can be read has no state and no title, and MRP keeps the app with no title
- **THEN** the merged value equals `NowPlaying::default()`

#### Scenario: Event that could not be read at connect
- **WHEN** a Companion event that could not be read came before the fetch answer, then an event that can be read has no state and no title, and MRP keeps the app with no title
- **THEN** the merged value equals `NowPlaying::default()`

### Requirement: A new app after Home is shown when it plays
An MRP app SHALL count as new when MRP names it after the last change of the Companion state or
title, and after Companion counted as seen. A change of the Companion rate alone, or of the MRP
state alone, SHALL NOT change which side is newer. When MRP has no title and a new app has the
state Playing or Seeking, the merged value SHALL show the MRP value, also when Companion reports
Stopped or nothing. An app that does not play, also a new one, SHALL give an empty value.

#### Scenario: Older background app after Home
- **WHEN** after Home MRP switches to an older app with no title and state Paused
- **THEN** the merged value stays equal to `NowPlaying::default()`

#### Scenario: New app starts
- **WHEN** after Home MRP names another app with no title yet and state Playing
- **THEN** the merged value shows that app and its state

#### Scenario: App stops before its title
- **WHEN** Companion still reports Stopped, a new app was shown with state Playing and no title, and its MRP state changes to Paused before MRP sends a title
- **THEN** the merged value equals `NowPlaying::default()` again

#### Scenario: Old app plays again
- **WHEN** the value is empty after Companion reported Stopped, and MRP changes only the state of the same app to Playing
- **THEN** the merged value stays equal to `NowPlaying::default()`

#### Scenario: Companion rate change only
- **WHEN** MRP named a playing app after Companion reported Stopped, and then only the Companion rate changes
- **THEN** the merged value still shows the MRP app

#### Scenario: Companion stops after the app
- **WHEN** Companion had a title and no state, MRP then named a playing app with no title, and then the Companion title is gone
- **THEN** the merged value equals `NowPlaying::default()`

### Requirement: A known empty Companion value counts as newer at the start
When the handle is made and the Companion value is already known, an empty Companion value
SHALL count as newer than the MRP app that exists at that time, and as newer than a first MRP
app that comes within 2 s, so that the value is empty after Home also on a new connection. An
MRP app that comes later SHALL count as newer.

#### Scenario: Connect while on Home
- **WHEN** the handle connects while the Home Screen shows, Companion is known and empty, and MRP names a paused app with no title
- **THEN** the merged value equals `NowPlaying::default()`

#### Scenario: First MRP app within 2 s
- **WHEN** the handle connects with a known empty Companion value and no MRP app, and MRP names a playing app with no title 1 s later
- **THEN** the merged value equals `NowPlaying::default()`

### Requirement: A Companion value known later counts as newer only than older apps
When the Companion value becomes known after the handle was made, it SHALL count as newer than
the MRP app that the merge already handled, but not than an MRP app that the merge handles in
the same turn or later. The 2 s window of the start SHALL NOT apply.

#### Scenario: New app and late Companion value at the same time
- **WHEN** the fetch at connect got no answer, and a new playing MRP app with no title and the first empty Companion event come at the same time
- **THEN** the merged value shows the new MRP app

### Requirement: The value after an empty value is a full copy
The first merged value after an empty value SHALL be a copy of the current MRP data with the
merged fields set, also when only Companion changed.

#### Scenario: Companion reports a new item after Home
- **WHEN** the value is empty and Companion reports Playing with a title that MRP also reports
- **THEN** the merged value has all MRP fields of that item

### Requirement: Companion data until MRP sends its first value
Until MRP sent its first value (see `mrp-now-playing`), the merged value SHALL hold the Companion
data. Once MRP sent it, the MRP data SHALL be the base, and a position held from the Companion
base SHALL be dropped.

#### Scenario: MRP first value is late
- **WHEN** Companion reports a playing title and MRP has not sent its first value
- **THEN** the merged value has the Companion title, state, rate and position

### Requirement: Companion-only value
Without MRP, or after MRP closes, the merged value SHALL hold the Companion data: title, state,
rate, duration, position, artwork image and subtitles on or off, and the app when Companion
sends it (not all apps send it). State Playing with rate 0 SHALL give rate 1.0.

#### Scenario: MRP closes
- **WHEN** MRP closes while Companion reports a playing title
- **THEN** the merged value has the Companion title, state and position

### Requirement: MRP-only value after Companion closes
When Companion closes, the merged value SHALL become the current MRP value and then follow each
MRP value as it is.

#### Scenario: Companion closes
- **WHEN** Companion closes while MRP reports a title with an artist
- **THEN** the merged value equals the MRP value

### Requirement: The merged value is sent only when it changed
The merged receiver SHALL see a change only when the merged value differs from the last one,
with the image compared by content. A first merged value that is not empty SHALL count as a
change. Over MRP alone, `AppleTv::now_playing` gives the MRP receiver (see `apple-tv-handle`),
whose first value is in `mrp-now-playing`.

#### Scenario: Same data again
- **WHEN** Companion sends an event that changes nothing in the merged value
- **THEN** the receiver sees no change

### Requirement: The known flag
`AppleTv::now_playing_known` SHALL be true when the value holds data from the device, so that an
empty value means that nothing plays. While MRP is open, it SHALL be true once the value holds
the first MRP value, because Companion may not report an item that was paused before connect.
Without open MRP, it SHALL be true once the Companion value is known. It SHALL be false when no
protocol is open.

#### Scenario: MRP open, first value not sent
- **WHEN** Companion is known and MRP has not sent its first value
- **THEN** `now_playing_known()` is false

#### Scenario: Nothing plays on both
- **WHEN** both protocols are connected, nothing plays, and MRP sent its first value
- **THEN** `now_playing_known()` is true and the value is empty

### Requirement: The known flag after a close or a late device state
After Companion closes, only a value that MRP sent SHALL count for the known flag. When the flag
is true, a later read of the value SHALL see that value or a newer one. When the device state at
connect comes after the 0.5 s limit of MRP, the first MRP value is empty, so the value can be
empty and known until that state comes.

#### Scenario: Companion closes before the first MRP value
- **WHEN** Companion closes while MRP is open and has not sent its first value
- **THEN** `now_playing_known()` is false

### Requirement: Companion data is known after the fetch or the first event
The Companion value SHALL be known after the device answered the now playing fetch at connect
without an error, unless an event that could not be read came first. Else it SHALL be known
after the first now playing event that can be read. A later fetch answer from `refresh` alone
SHALL NOT make it known.

#### Scenario: No fetch answer, later event
- **WHEN** the fetch at connect got no answer, MRP is not connected, and a now playing event arrives later
- **THEN** `now_playing_known()` becomes true

### Requirement: Waiting for the known flag
`AppleTv::wait_now_playing_known(limit)` SHALL wait until `now_playing_known` is true, at most
`limit`, and return its value. It SHALL return false at once when no protocol is open, and
before `limit` when all open protocols close.

#### Scenario: Protocols close while waiting
- **WHEN** a caller waits with a limit of 10 s and all protocols close after 1 s
- **THEN** the call returns false after about 1 s

### Requirement: One merge task per handle
A handle with Companion SHALL run one merge task, shared by its clones. The merged receiver
SHALL keep its last value and close when all clones of the handle are dropped. It SHALL also keep
its last value and close when all protocols of the handle have closed. When only MRP closes, it
SHALL stay open. The receivers of each protocol client act as `connection-lifecycle` says. A
handle from `connect_missing` SHALL have its own merge task; `apple-tv-handle` says what old
receivers get.

#### Scenario: Last clone dropped
- **WHEN** the last clone of the handle is dropped
- **THEN** a merged receiver keeps its last value and `changed()` returns an error

#### Scenario: MRP closes first
- **WHEN** MRP closes while Companion stays open
- **THEN** the merged receiver stays open and still sees changes

#### Scenario: All protocols close
- **WHEN** MRP and Companion have both closed
- **THEN** the merged receiver keeps its last value and `changed()` returns an error

### Requirement: The merge reads the protocol receivers while it writes
The merge task SHALL read the MRP and Companion receivers while it writes the merged receiver. A
caller should keep each `borrow()` short and not borrow another now playing receiver while it
holds one.

#### Scenario: New MRP value
- **WHEN** MRP sends a new value
- **THEN** the merge task reads the MRP receiver and then updates the merged receiver

### Requirement: The merged rate follows the merged state
The merged rate SHALL be 0 when the merged state is Paused or Stopped and the rate is not 0, because
Companion sends the new state about 0.4 s before the new rate. When the state Playing comes from
Companion with rate 0, the rate SHALL be 1.0. State Playing at a rate that is not a normal playback
speed SHALL be shown as `Seeking`.

#### Scenario: State before rate
- **WHEN** Companion reports Paused while its rate is still 1.0
- **THEN** the merged rate is 0.0

#### Scenario: Fast forward speed from Companion
- **WHEN** Companion reports Playing with rate 4.0 and the app lists no normal speed above 1.0
- **THEN** the merged state is `Seeking`
