# Spec Delta

## ADDED Requirements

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
