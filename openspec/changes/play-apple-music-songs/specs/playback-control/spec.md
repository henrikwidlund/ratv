# Spec Delta

## ADDED Requirements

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

## MODIFIED Requirements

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
