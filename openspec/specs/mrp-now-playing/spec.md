# mrp-now-playing Specification

## Purpose

Gives a caller one now playing value built from the MRP messages of the device: what the active
app plays, its state, rate, position, languages, chapters, play queue and commands, with the
helpers that read these values.

## Requirements

### Requirement: The state takes each received message
`NowPlayingState` SHALL do no I/O: a caller passes each received message to `apply` and reads
`now_playing`. `apply` SHALL return `Ok(true)` for a now playing message (state, content item,
now playing client, now playing player, client and player updates and removals, and default
commands) and `Ok(false)` for any other message. It SHALL fail when the payload of a now playing
message cannot be decoded, and then SHALL change nothing. For the client, see `mrp-connection`.

#### Scenario: Other message
- **WHEN** a caller applies a volume message
- **THEN** `apply` returns `Ok(false)`

#### Scenario: Broken payload changes nothing
- **WHEN** a caller applies a state message whose payload cannot be decoded
- **THEN** `apply` fails and `now_playing()` is the same as before

### Requirement: The state names the active app, item and player
`active_app` SHALL return the bundle id of the active app, `item_id` the id of the current item,
and `player_without_item` the bundle id and player id of the active player when it has a state but
no item. The MRP client uses `item_id` and `player_without_item` to ask for details (see the
requirements on requests below).

#### Scenario: Paused player without an item
- **WHEN** the active player of app A has state Paused and no item
- **THEN** `player_without_item()` names app A and that player, and `item_id()` is `None`

### Requirement: The value describes the active player of the active app
The MRP now playing value SHALL describe the active player of the active app: the bundle id and
display name of the app and the data of that player. Without an active app the value SHALL be
empty (equal to `NowPlaying::default()`). When the app has no active player that the library
knows, the value SHALL hold only the app, its name and the app's default command list.

#### Scenario: No app is active
- **WHEN** the device has not named an app, or removed the app that was active
- **THEN** the value equals `NowPlaying::default()`

#### Scenario: App without a known player
- **WHEN** the device names an app and sends its default commands, but no data for its active player
- **THEN** the value has `app`, `app_name` and `commands` from the default list, and all other fields are not set

### Requirement: Messages without a player
A player path without a player SHALL name the player `DEFAULT_PLAYER`. A state message without a
player path (the reply to a queue request) SHALL apply to the active player.

#### Scenario: Reply to a queue request
- **WHEN** the device answers a queue request with a state message that has no player path
- **THEN** the item in it becomes the item of the active player

### Requirement: The active app follows the client message, else the player message
The active app SHALL be the app of the last now playing client message that has a bundle id.
Until the first such message arrives, the app of the last now playing player message SHALL be
the active app, because tvOS 27.2 and 27.2.1 do not always send the client message.

#### Scenario: No client message
- **WHEN** the device sends a now playing player message for an app and no now playing client message
- **THEN** `app` is the bundle id of that app

#### Scenario: Client message seen
- **WHEN** a client message named app A, and a later player message names a player of app B
- **THEN** `app` stays A

### Requirement: Text fields come from the item, else from the now playing info
`title`, `artist` and `album` SHALL come from the metadata of the current item, else from the
now playing info of the player. The text fields that describe the item (for example title,
subtitle, artist, album, genre, series name, age rating and description) SHALL treat an empty
string from the device as not set.

#### Scenario: Empty title in the item
- **WHEN** the item metadata has an empty title and the now playing info has the title `Nocturne`
- **THEN** `title` is `Nocturne`

#### Scenario: Empty genre
- **WHEN** the item metadata has an empty genre
- **THEN** `genre` is `None`

### Requirement: Apple TV app extra fields are read from the info archive
For an item whose info archive holds `TVRAdditionalMetadata`, the value SHALL take the season,
episode number, episode title (as `subtitle`), genre and age rating (as `content_rating`) from
that archive when the item metadata does not set them. When the item metadata sets all five of
these fields, the archive SHALL add nothing. Else, when the episode is known and the series name
is not, `series_name` SHALL be the title. An archive that cannot be read SHALL add nothing.

#### Scenario: Episode in the Apple TV app
- **WHEN** the current item has only a title in its metadata and an info archive with season 2, episode 5 and an episode title
- **THEN** `season` is 2, `episode` is 5, `subtitle` is the episode title and `series_name` is the title

#### Scenario: Metadata wins
- **WHEN** the item metadata has a genre and the archive has another genre
- **THEN** `genre` is the genre of the metadata

### Requirement: The rate follows the state
`rate` SHALL be the finite rate of the now playing info, else the finite rate of the item. An item
rate of 0 while the state is Playing SHALL give 1.0, because the Apple TV app on tvOS 27.2 keeps the
item rate at 0 while a video plays. While the player state that the device sends is Paused or
Stopped and a rate is known, `rate` SHALL be 0.

#### Scenario: Apple TV app video plays
- **WHEN** the state is Playing, the item rate is 0 and the now playing info has no rate
- **THEN** `rate` is 1.0 and `state` is `Playing`

#### Scenario: Paused item with rate 1
- **WHEN** the state is Paused, the item has metadata and the item rate is 1.0
- **THEN** `rate` is 0.0

### Requirement: Duration and position come from one source
`duration` SHALL be the finite duration of the now playing info, else of the item metadata. A
duration below 0 SHALL be kept as the app sends it.
`elapsed` SHALL be the finite elapsed time of the now playing info with its timestamp, else the
elapsed time and timestamp of the item metadata, so that `elapsed` and `elapsed_timestamp`
always come from the same source.

#### Scenario: Position from the item
- **WHEN** the now playing info has no elapsed time and the item metadata has elapsed 30 with a timestamp
- **THEN** `elapsed` is 30 and `elapsed_timestamp` is the timestamp of the item metadata

### Requirement: Values that are not finite are dropped
The value SHALL never hold a NaN or infinite number. A number that is not finite SHALL count as
not sent: duration, elapsed time, rate and chapter lengths then use their other source as the
requirements above and below say, and release date, chapter starts, queue item lengths, skip
intervals and rating range SHALL be `None`. Such entries SHALL be removed from
`supported_rates`.

#### Scenario: NaN duration
- **WHEN** the device sends a NaN duration in the now playing info and no duration in the item
- **THEN** `duration` is `None`

#### Scenario: Infinite rate in the list
- **WHEN** the app lists the rates 1.0, infinity and 1.5
- **THEN** `supported_rates` is 1.0 and 1.5

### Requirement: A timestamp that is not finite is dropped
A timestamp that is not finite SHALL make `elapsed_timestamp` `None`. The timestamp SHALL NOT
come from the other source, because it always comes from the same source as the elapsed time.

#### Scenario: NaN timestamp
- **WHEN** the now playing info has elapsed 10 with a NaN timestamp and the item metadata has elapsed 30 with a timestamp
- **THEN** `elapsed` is 10 and `elapsed_timestamp` is `None`

### Requirement: An older state message is ignored
A state message whose state timestamp is older than the stored state timestamp of the player
SHALL change nothing.

#### Scenario: Message out of order
- **WHEN** the player has state Paused with timestamp 100, and a message with state Playing and timestamp 90 arrives
- **THEN** `state` stays `Paused`

### Requirement: Item updates merge into the stored item
A content item update SHALL change only the fields it sets on the stored item with the same
identifier. A new list of alternative formats, language options or chapters SHALL replace the
old list. An update for an item that is not stored SHALL be ignored.

#### Scenario: Update sets the title only
- **WHEN** the stored item has a title and an artist, and an update sets a new title
- **THEN** the value has the new title and the old artist

### Requirement: Pushed queues keep known details
When the device pushes a queue, an item that is already stored SHALL keep its language options,
chapters and description if the pushed item lacks them. When the pushed queue ends at its
current item and that item has the same identifier as the stored current item, the known next
items SHALL stay.

#### Scenario: Pushed item without chapters
- **WHEN** the stored current item has chapters and the device pushes the same item without chapters
- **THEN** `chapters` keeps the chapters

### Requirement: Language lists hold only what the device lists
`audio_languages` and `subtitle_languages` SHALL hold the options that the device lists for the
item, in its order. `audio_language` and `subtitle_language` SHALL be the current options. An
automatic subtitle option (tag `__AUTO__`) that is current but not listed SHALL NOT be added to
`subtitle_languages`, because the Apple TV app on tvOS 27.2 does not list it and refuses it in a
command. `subtitles_auto` SHALL then be true and `subtitle_language_index` `None`.

#### Scenario: Auto subtitles not listed
- **WHEN** the current subtitle option is automatic and the list has no automatic option
- **THEN** `subtitle_languages` is the list as sent, `subtitles_auto()` is true and `subtitle_language_index()` is `None`

### Requirement: The current option is found in the list
`language_index` SHALL return, for an automatic option, the first automatic entry; else, for an
option with an identifier, the first entry with that identifier; else the first equal entry.
It SHALL return `None` when there is no such entry. `audio_language_index` and
`subtitle_language_index` SHALL apply this to the current option and its list;
`subtitle_language_index` SHALL NOT use `captions_enabled`.

#### Scenario: Same identifier, other fields differ
- **WHEN** the current option has identifier `en` and a display name that differs from the list entry with identifier `en`
- **THEN** the index of that entry is returned

### Requirement: Subtitle state
`subtitle_state` SHALL return, in this order: `None` if the subtitle list is empty; `Auto` if the
current option is automatic; `Off` if `captions_enabled` is false; `Track(i)` with the index of
the current option if it is in the list; `None` if subtitles are on but the track is not known
(a current option that is not in the list, or `captions_enabled` true without a current option);
else `Off`.

#### Scenario: Captions off
- **WHEN** the list is not empty, the current option is a listed track and `captions_enabled` is false
- **THEN** `subtitle_state()` is `Off`

#### Scenario: Track not in the list
- **WHEN** the list is not empty and the current option is not automatic and not in the list
- **THEN** `subtitle_state()` is `None`

### Requirement: Chapters have a start and a length
`chapters` SHALL list the chapters of the current item with title, start and length. A length
that the app does not send, or sends as a value that is not finite or below 0, SHALL be computed
from the next chapter start, or for the last chapter from an item duration above 0. A computed
length below 0 SHALL be `None`.

#### Scenario: Apps send only starts
- **WHEN** an item of 100 s has chapters that start at 0 and 40 without lengths
- **THEN** the lengths are 40 and 60

### Requirement: Chapter helpers use fixed margins
`chapter_index` and `next_chapter_start` SHALL use a 1 s margin, so a position up to 1 s before a
chapter start counts as in that chapter. `previous_chapter_start` SHALL return the start of the
current chapter, or of the previous one in the first 3 s of a chapter. Chapters without a start
SHALL be skipped. The helpers expect chapters sorted by start. `chapter_index` SHALL be `None`
before the first chapter with a start. A NaN position SHALL give `None`.

#### Scenario: Right after a seek to a chapter start
- **WHEN** chapters start at 0 and 40 and the position is 39.5
- **THEN** `chapter_index` is 1 and `next_chapter_start` is `None`

#### Scenario: Early in a chapter
- **WHEN** chapters start at 0 and 40 and the position is 41
- **THEN** `previous_chapter_start` is 0

### Requirement: Chapter jumps prefer the app command
`next_chapter_jump` and `previous_chapter_jump` SHALL return `ChapterJump::Command` when the
enabled commands have the next or previous chapter command. Else they SHALL return a seek to
the next chapter start, or to the previous chapter start (0 before the first start when
chapters exist), and `None` without a position or without such a start.

#### Scenario: App without chapter commands
- **WHEN** the app does not list the next chapter command, chapters start at 0 and 40 and the position is 10
- **THEN** `next_chapter_jump` is `Seek(40.0)`

### Requirement: Chapter jumps of the value use the position at a time
`NowPlaying::next_chapter_jump(now)` and `previous_chapter_jump(now)` SHALL use the position at
`now`, so a `now` that is not finite SHALL give `None` unless the app lists the chapter command.
`can_next_chapter` and `can_previous_chapter` SHALL be true when the matching jump is not `None`.

#### Scenario: Time not finite
- **WHEN** chapters exist, the app does not list the previous chapter command, and `now` is NaN
- **THEN** `previous_chapter_jump(now)` is `None` and `can_previous_chapter(now)` is false

### Requirement: The play queue after the current item
`up_next` SHALL list the queue items after the current item, each with id, title, artist and
length. A length below 0 SHALL be kept as the app sends it.

#### Scenario: Queue of three
- **WHEN** the queue has three items and the current item is the first
- **THEN** `up_next` has the second and third item

### Requirement: The command list is the enabled commands
`commands` SHALL list the commands of the player that are not disabled, or of the app's default
list when the player has no list. `supports` SHALL be true only for a command in that list.
`listed` SHALL return `None` when the list is empty, else whether the list has the command. An
empty list means that the app sent no list or nothing plays, so the command can still work.

#### Scenario: Disabled command
- **WHEN** the player lists Pause as disabled
- **THEN** `supports(Command::Pause)` is false and `commands` has no Pause

#### Scenario: No list
- **WHEN** the app sent no command list
- **THEN** `listed(Command::Pause)` is `None`

### Requirement: The command list can come after connect
Right after connect, the value SHALL hold an empty command list until the app's list arrives. This
also holds for the values that come with the list (rates, skip intervals, like state, rating
range) and the helpers that use them. A caller should wait until the list is not empty, or use
`AppleTv::wait_for_state` (see `playback-control`).

#### Scenario: List not there yet
- **WHEN** the device has named the app but has not sent its command list
- **THEN** `commands` is empty and `supports(Command::Pause)` is false

### Requirement: Command details come from the first enabled entry
When the player lists a command more than once, the supported rates, skip intervals, like and
dislike state, rating range and shuffle and repeat modes SHALL come from the first enabled entry
of that command, else from its first entry. `supported_rates` SHALL hold the listed rates also
when the playback rate command is not enabled. `liked` and `disliked` SHALL be `None` when the
app does not list the like or dislike command.

#### Scenario: Disabled entry first
- **WHEN** the player lists ChangePlaybackRate first disabled with no rates, then enabled with rates 1.0 and 1.5
- **THEN** `supported_rates` is 1.0 and 1.5

### Requirement: A rate is accepted only when listed
`listed_rate` SHALL return the listed rate closest to the given rate within 0.01, or 1.0 for a
rate within 0.01 of 1.0 when `playback_speeds` is not empty. It SHALL return `None` when the
playback rate command is not enabled. `accepts_rate` SHALL be true exactly when `listed_rate`
is not `None`.

#### Scenario: Rate not listed
- **WHEN** the command is enabled with rates 0.5 and 1.5, and the caller asks for 1.25
- **THEN** `accepts_rate(1.25)` is false

### Requirement: Normal speed, or fast forward or rewind speed
`is_playback_speed` SHALL be true for NaN, for a rate within 0.01 of 1.0 and for a rate in
`playback_speeds`, and false for 0 and below. When the app lists no normal speed other
than 1.0, rates above 0 and below 2.0 SHALL count as normal speeds.

#### Scenario: No speeds listed
- **WHEN** the app lists no rates
- **THEN** `is_playback_speed(1.5)` is true and `is_playback_speed(2.0)` is false

### Requirement: Skip interval
`skip_interval` SHALL return the app's interval when it is in the range of positive normal 32-bit
floats (from `f32::MIN_POSITIVE` to `f32::MAX`), else 10 s, because the device sends the interval as
a 64-bit float but the MRP skip command sends a 32-bit float. The result SHALL always be above 0.

#### Scenario: Interval too large for the command
- **WHEN** the app's skip forward interval is 1e300
- **THEN** `skip_interval(true)` is 10.0

#### Scenario: App interval
- **WHEN** the app's skip backward interval is 15
- **THEN** `skip_interval(false)` is 15.0

### Requirement: Rates within 0.01 are the same
`same_rate` SHALL be true when two rates differ by less than 0.01, and false when one of them is
NaN or infinite.

#### Scenario: Close rates
- **WHEN** the rates are 1.0 and 1.005
- **THEN** `same_rate` is true

### Requirement: Position at a given time
`now` is MRP time: seconds since 2001-01-01 (see `cocoa_time`).
`position` SHALL return the elapsed time moved forward by the rate from its timestamp to `now`,
with a timestamp after `now` counted as `now`. Without a timestamp or a rate it SHALL return the
elapsed time.

#### Scenario: Playing for 5 s
- **WHEN** elapsed is 10 at timestamp 100, the rate is 1.0, the duration is 60 and `now` is 105
- **THEN** the position is 15

#### Scenario: Device clock ahead
- **WHEN** elapsed is 10 at timestamp 110 and `now` is 105
- **THEN** the position is 10

### Requirement: Position limits
The position SHALL never be below 0 or above a duration greater than 0. Inputs that are not finite
SHALL count as not set. The position SHALL be `None` without an elapsed time, for a `now` that is
not finite, or for a result that is not finite.

#### Scenario: Past the end
- **WHEN** elapsed is 50 at timestamp 100, the rate is 1.0, the duration is 60 and `now` is 120
- **THEN** the position is 60

### Requirement: Known duration
`known_duration` SHALL return the duration only when it is above 0, because live content can send 0.

#### Scenario: Live stream
- **WHEN** the duration is 0
- **THEN** `known_duration()` is `None`

### Requirement: Audio format
`audio_format` SHALL hold the format of the audio that plays as the item sends it, including its
tier (`AudioTier`). `four_cc` SHALL turn a codec code into its four character text.

#### Scenario: Dolby Atmos codec
- **WHEN** the codec code is the code of `ec+3`
- **THEN** `four_cc` returns `ec+3`

### Requirement: The first value waits for the connect state
The MRP client SHALL send its first now playing value when the state that the device sends at
connect is complete: the reply to the updates request came, and the active player has its item or
the reply to the item request came. It SHALL send it at the latest 0.5 s after connect. Until then
the value SHALL be empty (`NowPlaying::default()`). The first value SHALL count as a change, also
when it is empty. A caller can wait for it with `changed()` on a receiver from `now_playing()`.

#### Scenario: Nothing plays
- **WHEN** the device sends no app and answers the updates request
- **THEN** a receiver from `now_playing()` sees a change with an empty value

#### Scenario: Device state is late
- **WHEN** the device does not answer the updates request
- **THEN** the first value is sent 0.5 s after connect

### Requirement: Details are requested when the item changes
Each time the current item changes to an item with an identifier, the MRP client SHALL ask the
device for the queue with up to 10 items, with metadata, chapters, description and language
options, because pushed items often lack these details.

#### Scenario: New track
- **WHEN** the current item changes
- **THEN** the client sends one queue request for 10 items with language options and chapters

### Requirement: A missing item is requested once per player
When the active player has a state but no item, the MRP client SHALL ask the device for the
current item, because a new connection gets no item for a paused player in the background. It
SHALL NOT ask again for the same player until that player had an item or another player was
active.

#### Scenario: Paused app in the background
- **WHEN** after connect the active player has state Paused and no item
- **THEN** the client sends one item request, and a reply without an item does not cause a second request

### Requirement: Changes are sent once per read and only when the value differs
After the first value, the MRP client SHALL build the value at most once for each batch of received
data, and only when the batch holds a now playing message, and SHALL send it to the `now_playing()`
receivers only when it differs from the last value. The receivers after a close are described in
`connection-lifecycle`.

#### Scenario: Same value again
- **WHEN** the device sends a state message that does not change the value
- **THEN** receivers see no change

### Requirement: Position at a system time
`NowPlaying::position_at` SHALL take a `SystemTime` and return the same value as `position` with
that time in MRP time. A time before 2001-01-01 SHALL be a negative MRP time.

#### Scenario: Playing for 5 s
- **WHEN** elapsed is 10 at timestamp 100, the rate is 1.0, the duration is 20 and the time is 105 s after 2001-01-01
- **THEN** `position_at` is 15

### Requirement: Queue requests carry the request fields of iOS
Each playback queue request of the MRP client SHALL set `returnContentItemAssetsInUserCompletion`
to true and carry a `requestID` with a new UUID in upper case: the details request, the item
request (also from `refresh`) and the image request of `artwork`. A request SHALL NOT carry a
label, a caching policy or the legacy flag. How the answers are read SHALL NOT change.

#### Scenario: New track
- **WHEN** the current item changes
- **THEN** the details request has `returnContentItemAssetsInUserCompletion` true and a `requestID`, and no label, caching policy or legacy flag

#### Scenario: Two requests
- **WHEN** a caller calls `refresh` two times
- **THEN** the two item requests have different `requestID` values, and neither has a label, a caching policy or the legacy flag

#### Scenario: Image request
- **WHEN** a caller calls `artwork(300, 0)`
- **THEN** the request has `returnContentItemAssetsInUserCompletion` true, a `requestID` and the image width 300, and no label, caching policy or legacy flag

### Requirement: Queue requests name the active player
Each playback queue request of the MRP client SHALL carry the player path of the active player
("The player path names the active player as the device named it"). When that path does not
exist, the request SHALL carry no player path.

#### Scenario: Paused app in the background
- **WHEN** after connect the active player of `com.apple.TVMusic` has state Paused and no item
- **THEN** the client sends one item request with a player path whose client is `com.apple.TVMusic`, and the item of the answer is in the now playing value

#### Scenario: Refresh while nothing plays
- **WHEN** the device named no app and a caller calls `refresh`
- **THEN** the item request has no player path

### Requirement: The player path names the active player as the device named it
The player path of the MRP client SHALL have an origin with type 2, the name from the device
info of the connect as display name, and an identifier that is not 0 and stays the same for the
connection. Its client and player SHALL be the kept messages of the active app and its active
player. It SHALL have no player part when the device named no player. It SHALL NOT exist without
an active app.

#### Scenario: The same origin for the connection
- **WHEN** a caller sends two commands on one connection while an app is active
- **THEN** both player paths have the same origin identifier, and it is not 0

#### Scenario: No player from the device
- **WHEN** the device named an active app and sent its state without a player, and a caller calls `pause`
- **THEN** the player path has an origin and a client and no player part

#### Scenario: A later device info with another name
- **WHEN** the device sends a second device info with another name, and a caller then sends a command
- **THEN** the origin of the player path has the name of the first device info

### Requirement: A player path is at most 12 288 bytes
A player path of more than 12 288 bytes after encoding SHALL NOT be sent: commands and queue
requests SHALL then carry no player path, as without an active app. `PlayerPathBytes::new` of
`ratv-mrp` SHALL return `None` for such a path.

#### Scenario: A very long device name
- **WHEN** the name in the device info is 13 000 bytes long, an app is active and a caller calls `pause`
- **THEN** the device gets `Pause` without a player path

### Requirement: The state keeps the client and player messages of the device
`NowPlayingState` of `ratv-mrp` SHALL keep, for each app and each player, the fields of the
client and player messages that the device sent. A later message SHALL replace a kept field only
when it carries that field, and a repeated field only when it has an entry. A player message
without an identifier SHALL NOT be kept.

#### Scenario: A thin path after a full client
- **WHEN** the device sends a client with bundle identifier `app`, process id 42 and display name `App`, and then a state whose path has only the bundle identifier `app`
- **THEN** the kept client has process id 42 and display name `App`

#### Scenario: A repeated field
- **WHEN** a kept client has two entries in its bundle identifier hierarchy, and the device sends the client with one other entry
- **THEN** the kept client has only the new entry

#### Scenario: A player without an identifier
- **WHEN** the device sends a state whose path has a player with a display name and no identifier
- **THEN** no player message is kept, and `active_player` gives no player

### Requirement: Kept client and player messages hold only what iOS writes
A kept client message SHALL NOT hold its fields 5 and 9, a process id of 0 or less, or a user id
of 0. A kept player message SHALL NOT hold its field 3 or an audio session type of 0. A kept
message of more than 4096 bytes after encoding, measured after the merge, SHALL be cut: a client
to its bundle identifier and display name, a player to its identifier.

#### Scenario: Cleared fields
- **WHEN** the device sends a client with process id 0, user id 0, a visibility value and bundle identifier `app`
- **THEN** the kept client has the bundle identifier and none of the three other fields

#### Scenario: A very large client message
- **WHEN** two client messages for one app, each below 4096 bytes, merge to 5000 bytes
- **THEN** the kept client has only its bundle identifier and its display name

### Requirement: The state gives the active player
`NowPlayingState::active_player` of `ratv-mrp` SHALL return the kept client of the active app and
the kept player of its active player, no player when none is kept, and `None` without an active
app. `active_player_version` SHALL change when that result changes and SHALL stay when a
message changes none of it.

#### Scenario: App with a player
- **WHEN** the device named the active app `app` and its player `player-1`
- **THEN** `active_player` returns the client of `app` and the player `player-1`

#### Scenario: No app
- **WHEN** the device named no app
- **THEN** `active_player` returns `None`

#### Scenario: The same message again
- **WHEN** the device sends the same client and player again
- **THEN** `active_player_version` is the same number as before the message

#### Scenario: A new display name
- **WHEN** the device sends the active client with another display name
- **THEN** `active_player_version` is another number

### Requirement: The protocol crate appends an encoded player path
`try_encode_with_path` of `ratv-mrp` SHALL write a `SendCommandMessage` or a
`PlaybackQueueRequestMessage` and append the given `PlayerPathBytes` as its `playerPath` field,
without an allocation. The result SHALL decode to the same message as an encode with the field
set. With no bytes, or when the message has its own player path, nothing SHALL be appended. The
size check SHALL count the appended field.

#### Scenario: Command with appended path
- **WHEN** `Play` is encoded with the bytes of a path
- **THEN** it decodes to `Play` with that path as its player path

#### Scenario: A message with its own path
- **WHEN** a command that has a player path is encoded with other path bytes
- **THEN** it decodes to the command with its own path

#### Scenario: No bytes
- **WHEN** a queue request is encoded with no path bytes
- **THEN** the output is the same as from `try_encode`

#### Scenario: Too large only with the path
- **WHEN** a command fits the given size without the path bytes and not with them
- **THEN** the call returns the full length and writes nothing

### Requirement: The state depends on the rate
`state` SHALL be the playback state of the player, with these changes: `None` for a paused
player whose item has no metadata; `Paused` for state Playing with a now playing info rate of 0;
`Seeking` for state Playing at a rate that is not a normal playback speed (see
`is_playback_speed`).

#### Scenario: Playing at a fast forward speed
- **WHEN** the player is Playing with rate 8.0 and the app lists no normal speed above 1.0
- **THEN** `state` is `Seeking`

#### Scenario: Playing with info rate 0
- **WHEN** the player is Playing and the now playing info has rate 0
- **THEN** `state` is `Paused`

#### Scenario: Paused player without an item
- **WHEN** the player state is Paused and the player has no item metadata
- **THEN** `state` is `None`

### Requirement: The normal playback speeds
`playback_speeds` SHALL return the listed rates above 0 and up to 2.0, with 1.0 added, sorted,
with rates within 0.01 counted as one. It SHALL be empty when the app lists no such rate other
than 1.0. A caller should show them only when the playback rate command is enabled.

#### Scenario: Fast forward rates only
- **WHEN** the app lists the rates 4.0 and 8.0
- **THEN** `playback_speeds()` is empty

#### Scenario: Normal speeds
- **WHEN** the app lists the rates 0.5, 1.0, 1.5 and 8.0
- **THEN** `playback_speeds()` is 0.5, 1.0 and 1.5
