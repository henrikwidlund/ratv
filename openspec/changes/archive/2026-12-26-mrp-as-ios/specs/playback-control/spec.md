# Spec Delta

## ADDED Requirements

### Requirement: MRP commands carry a command id and send options
Each playback command that the MRP client sends SHALL carry the option `commandID` with a new
UUID in upper case and the option `sendOptions` with the value 0, written as a field. The options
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
named it"). When that path does not exist, the command SHALL carry no player path.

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
