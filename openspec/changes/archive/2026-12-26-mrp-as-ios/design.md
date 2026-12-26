# Design

## Context

See proposal.md for the reason. This file compares the MRP client of ratv with the MRP client
of iOS row by row, and says how each difference is removed or why it stays.

### Sources and evidence

The iOS side comes from a code read of iOS 27.3.1 (iPhone17,3, build 24C101): the daemon
`mediaremoted` and the frameworks MediaRemote, MediaPlaybackCore and MediaPlayer. The MRP client
of iOS is the class `MRDTransportExternalDevice` in `mediaremoted`. The TV Remote of iOS uses
MediaRemote only to set the active system endpoint; its buttons go over Companion.

Each row of the table below has an evidence level:

- `code`: read in the iOS code. The row names the method.
- `assumed`: not proven by the read. The row says what is assumed.
- `not read`: the code that decides it was not opened.

Facts that hold for the whole table:

- No capture of the MRP messages of an iPhone exists. Every iOS row is a code read.
- The code of tvOS was not read. What the Apple TV does with each field is known only from
  device tests.
- The field numbers of every message that ratv sends match the writers of iOS (checked: device
  info, header, updates request, command, command options up to 92, queue request 1 to 24, the
  volume messages, button, voice).
- iOS 27.3.1 has no sender for MRP touch, HID events, HID registration, voice input, wake,
  keyboard session or text input. For wake, voice input and touch the methods are empty. For
  the keyboard session the message class exists and no sender was found; for text input no
  sender was found.
- The options of a command, the request id and the label of a queue request, and the details
  of a volume message are not built in `mediaremoted`. The app that calls MediaRemote builds
  them (for example the system UI with its media controls), and `mediaremoted` forwards them as
  given. So a value that names the sender names that app. Which app that is was not read.

The rule of this change (ADR 0046): a field is sent only when the read shows its value. A
field with a part that is not known is not sent, and is listed under Non-Goals.

### Current State Analysis

Measured against commit `3be1bcb`. Short paths: `messages.rs` is
`crates/ratv-mrp/src/messages.rs`, `envelope.rs` is `crates/ratv-mrp/src/envelope.rs`,
`player.rs` is `crates/ratv-mrp/src/player.rs`, `mrp.rs` is `crates/ratv/src/mrp.rs`.

What ratv does today:

- `messages::device_info` (`messages.rs:35`) builds the device info with 17 fields. The connect
  sends it with the identifier "0" and waits for the device info of the device (`mrp.rs:763`,
  `mrp.rs:768`).
- After that the connect sends, in one write: `SET_CONNECTION_STATE` `Connected` without an
  identifier (`mrp.rs:799`), `CLIENT_UPDATES_CONFIG` with the identifier "1" (`mrp.rs:800`),
  `GET_KEYBOARD_SESSION` with "2" (`mrp.rs:805`) and the three volume queries with "3", "4" and
  "5" (`mrp.rs:694`, `mrp.rs:812`).
- `messages::client_updates_config` (`messages.rs:68`) asks for now playing, artwork, volume,
  keyboard and output device updates.
- A request of a caller gets a number as its identifier, from a counter that starts at 6
  (`mrp.rs:831`, `mrp.rs:1013`). `id_str` writes it as text (`mrp.rs:705`). The answer is
  matched by this number: `Outbox::pending` holds `(u32, sender)` pairs (`mrp.rs:621`), and
  `dispatch` parses the identifier of each received message as a number (`mrp.rs:1964`).
- The task sends its own requests with fixed words: "details" (`mrp.rs:1703`) and "item"
  (`mrp.rs:1557`, `mrp.rs:1712`). The first now playing value waits for the answers with the
  identifiers "1" and "item" (`mrp.rs:1624`, `mrp.rs:1625`).
- The encoders `encode`, `try_encode` and `encode_type` (`envelope.rs:153`, `envelope.rs:164`,
  `envelope.rs:186`) write the type, the identifier when one is given, and the payload
  (`envelope.rs:208`). No sent message has field 85. The decoder reads field 85
  (`envelope.rs:55`).
- A command is `SendCommandMessage` with the command, the options of its value if it has one,
  and no player path (`messages.rs:86`). `run_command` sends it as a request (`mrp.rs:1231`).
- The queue requests: `playback_queue_request` for the image, with field 13 true
  (`messages.rs:397`); `playback_queue_item` (`messages.rs:487`) and `playback_queue_details`
  (`messages.rs:499`) without field 13. None has a player path. The callers are `artwork`
  (`mrp.rs:1260`), `refresh` (`mrp.rs:898`) and the task (`mrp.rs:1697`).
- `set_volume`, `set_muted` and `set_output_volume` send their message without an identifier
  and do not wait (`mrp.rs:1278`, `mrp.rs:1300`, `mrp.rs:1383`). The messages have no details
  (`messages.rs:290`, `messages.rs:377`).
- `close`, and the drop of the last clone, send the rest of the outbox and then TEARDOWN
  (`mrp.rs:1936`, `mrp.rs:1949`). No MRP message says that the client leaves.
- The task stores the output UID for the clients in `Shared::output_uid` (`mrp.rs:611`,
  `mrp.rs:671`). The clients have no view of the active player; only the task has the
  `NowPlayingState`. `NowPlayingState::player_without_item` (`player.rs:1181`) returns a
  `PlayerRef` (`player.rs:91`) with the bundle id and the player id.
- Of a client message of the device, the state keeps the bundle id and the display name
  (`player.rs:1000`, `player.rs:1300`). Of a player message it keeps the identifier
  (`player.rs:805`, `player.rs:1009`); a state without a named player is kept under the id
  `MediaRemote-DefaultPlayer` (`player.rs:17`). The other fields of both messages are dropped.
  The number of kept clients and players has no own limit: an entry is removed when the device
  removes it.
- The name of the device is in its device info (`crates/ratv-mrp/src/generated.rs:2237`), which
  the client keeps (`mrp.rs:858`).
- Siri over MRP: `start_siri` registers a voice input device (`mrp.rs:1128`) and holds the Siri
  button (`mrp.rs:1119`). Each packet is sent with `Client::send` (`mrp.rs:266`); the message
  is filled again without an allocation (`mrp.rs:293`).
- `rng::uuid_string` (`crates/ratv/src/rng.rs:34`) formats a UUID in upper case into a new
  `String`.
- The `.proto` files and the generated code know the message types up to 138, and every field
  that this change sends (`crates/ratv-mrp/src/generated.rs`).
- The fake MRP device answers a request with the identifier of the request
  (`crates/ratv/tests/support/mrp_device.rs:439`).

### The comparison

"Row" is a number to refer to a line of the comparison; the numbers have gaps, because rows
without a difference are listed after the table.

| Row | iOS 27.3.1 | ratv at `3be1bcb` | Evidence | This change |
|-----|------------|-------------------|----------|-------------|
| 4 | `GET_KEYBOARD_SESSION` is never sent | sent at connect (`mrp.rs:805`) | code: no caller in `mediaremoted` or MediaRemote | stays (D9) |
| 5 | The volume queries are sent only when a client asks | sent at connect and after a change of the output UID (`mrp.rs:812`, `mrp.rs:1720`) | code | stays (D9) |
| 7 | `DEVICE_INFO_UPDATE` when the local device info changes; `UPDATE_ACTIVE_SYSTEM_ENDPOINT` when the endpoint changes | not sent | code: `_localDeviceInfoDidChangeNotification:`, `_activeSystemEndpointDidChangeNotification:` | not sent (Non-Goals) |
| 8 | Close: `SET_CONNECTION_STATE` with state 3 (`Disconnected`) and an error, then the channel closes | TEARDOWN only (`mrp.rs:1949`) | code: `-[MRAirPlayTransportConnection closeWithError:]`; not read: the error value | state 3 without an error (D8) |
| 11 | Device info 5 `applicationBundleIdentifier`: `com.apple.mediaremoted` | `com.apple.TVRemote` (`messages.rs:41`) | code: `-[MRDDeviceInfoDataSource _currentDeviceInfo]`, and the bundle id in the binary | `com.apple.mediaremoted` (D1) |
| 12 | Device info 6 `applicationBundleVersion`: the `CFBundleVersion` of the info dictionary. `mediaremoted` has no `Info.plist` file; the info dictionary inside its binary has no version key. So the field is not sent | "344.28" (`messages.rs:42`) | code, and the info dictionary read in full; not checked: whether the system adds the key at run time (it is not known to do so) | not sent (D1) |
| 14 | Device info 8 `lastSupportedMessageType`: 139. A type below this value counts as supported | 108 (`messages.rs:44`) | code: `-[MRSupportedProtocolMessages initWithAllSupportedMessages]` | 139 (D1) |
| 15 | Device info 9 `supportsSystemPairing` and 10 `allowsPairing` come from settings | both true (`messages.rs:45`) | not read: the values of the settings | stay (Non-Goals) |
| 16 | Device info 12 `systemMediaApplication`: `com.apple.Music`, or `com.apple.sonic.music` when the setting `SonicMusicEnabled` is on. 31 `systemPodcastApplication`: `com.apple.podcasts`, or `com.apple.sonic.podcasts` when `SonicPodcastsEnabled` is on. 43 `systemBooksApplication`: `com.apple.iBooks` | 12 is `com.apple.TVMusic` (`messages.rs:47`); 31 and 43 are not set | code: `_MRMediaRemoteCopyLocalDeviceSystemMediaApplicationDisplayID` and its two sister functions; assumed: the two settings are not set on a normal phone (a setting that is not set reads as off) | `com.apple.Music`, `com.apple.podcasts`, `com.apple.iBooks` (D1) |
| 17 | Device info 17 `sharedQueueVersion`: 3 | 2 (`messages.rs:51`) | code | 3 (D1) |
| 18 | Device info 15 `supportsExtendedMotion`: set only on an Apple TV | true (`messages.rs:50`) | code | not set (D1) |
| 20 | Device info: about 30 more fields for groups, clusters and AirPlay, written when they have a value | not set | not read: the values on a real iPhone | stay unset (Non-Goals) |
| 21 | Device info 59 and 60 are set when the phone is an AirPlay receiver; 61 is removed before the send | not sent | not read: the values of 59 and 60 | stay unset (Non-Goals) |
| 22 | Updates request: now playing, volume and output device true; keyboard always false; artwork false; `systemEndpointUpdates` and `subscribedPlayerPaths` come from the clients of the daemon | now playing, artwork, volume, keyboard and output device true (`messages.rs:68`) | code: `-[MRDTransportExternalDevice currentClientUpdatesConfigMessage]`; not read: what the clients of the daemon ask for | artwork false and keyboard false (D2); system endpoint false and no player paths stay (Non-Goals) |
| 23 | Header 2 `identifier`: a UUID string, only when the sender wants an answer | a number as text, or "details" or "item" (`mrp.rs:705`, `mrp.rs:1703`, `mrp.rs:1557`) | code: `-[MRProtocolClientConnection _sendMessage:reply:]` | UUID (D3) |
| 24 | Header 85 `uniqueIdentifier`: a UUID string on every message | never sent (`envelope.rs:208`) | code: `-[MRProtocolMessage init]` | sent on every message (D3) |
| 27 | `SET_VOLUME` and `SET_VOLUME_MUTED` are sent with an identifier | sent without (`mrp.rs:1278`, `mrp.rs:1300`, `mrp.rs:1383`) | code: the senders in `mediaremoted` | identifier, no wait (D7) |
| 28a | Command option 32 `commandID`: a new UUID string, when the caller set none | not sent (`messages.rs:86`) | code: `_MRMediaRemoteResolveCommandOptions` | new UUID (D4) |
| 28b | Command option 17 `sendOptions`: always written, also as 0. The value is the option number of the caller: 0 is `None`, 1 is `LaunchApplication`. `MPCMediaRemoteController` gives 1 for the command 132 only, else 0 | not sent | code; assumed: the media controls of the system UI send through `MPCMediaRemoteController` | 0 as an explicit field (D4) |
| 28c | Command option 33 `senderID`: the text `SenderDevice = <…>, SenderBundleIdentifier = <…>, SenderPID = <…>` with the localized model name, the bundle id of the calling app and its process id | not sent | code for the format and the model name; not read: which app calls, so its bundle id | not sent (Non-Goals) |
| 29 | Command 3 `playerPath`: the resolved path with three parts. Origin: type 2, the name of the device from its device info as display name, and an identifier that iOS makes one time for the connection: four characters packed into 32 bits. Client and player: the messages that the device sent, as stored. iOS writes field 1 of a client only above 0, its fields 4 and 5 and field 4 of a player only when not 0, and it maps the number of field 5 | not set (`messages.rs:90`) | code: `_onWorkerQueue_registerCustomOriginWithUserInfo:`, `-[MROrigin protobuf]`, `-[MRClient protobuf]`, `-[MRPlayer protobuf]`, `_MRNowPlayingPlayerPathResolveExternalDevicePlayerPath`; not read: the set of characters of the identifier, what makes a device a "companion" (such a device gets the fixed identifier `CMPN`), and the map of client field 5 | the full path without client field 5 (D5) |
| 30 | Other options (`remoteControlInterface`, `contextID` and more) only when the calling app sets them | not sent | not read: the callers | not sent (Non-Goals) |
| 31 | The language option is a keyed archive of `MRLanguageOption` with six keys. The decoder of iOS also takes an archive of `_MRLanguageOptionProtobuf` | an archive of `_MRLanguageOptionProtobuf` (`messages.rs:210`) | code for the key names; not read: the value type of each key | stays (Non-Goals) |
| 32 | The command options have fields after 92 | the `.proto` file ends at 92; ratv sends none of them | code; not read: three of the four field numbers | no change (Non-Goals) |
| 33a | Queue request 13 `returnContentItemAssetsInUserCompletion`: always true | only in the image request (`messages.rs:397`) | code: `-[MRPlaybackQueueRequest protobuf]` | true on every queue request (D6) |
| 33b | Queue request 11 `requestID`: a new UUID string, when the caller set none | not sent | code: `__MRMediaRemoteRequestNowPlayingPlaybackQueueForPlayer` | new UUID (D6) |
| 33c | Queue request 14 `playerPath`: as row 29 | not sent | code: `-[MRPlaybackQueueRequestMessage initWithRequest:forPlayerPath:]` | the full path (D6) |
| 33d | Queue request 16 `label`: the label of the caller, else the process name of the calling app, a hyphen and its process id | not sent | code for the rule; not read: which app calls | not sent (Non-Goals) |
| 33e | Queue request 15 `cachingPolicy`: written only when it is not 0; it is 2 in the legacy now playing info and artwork calls and in the queue requests of `MRV1NowPlayingController` and `MRV3NowPlayingController`. 17 `isLegacyNowPlayingInfoRequest`: written only when true, in the two legacy calls. A plain queue request has neither | not sent | code for the rule; assumed: the system UI makes a plain request (which call it makes was not read) | not sent (D6) |
| 34 | Range, image size and include flags of a queue request come from the calling app | fixed ranges (`mrp.rs:425`, `mrp.rs:1702`) | not read | stay (Non-Goals) |
| 35 | `SET_VOLUME` has 3 `details` with ten fields. Read: the initiator text, a new UUID as request id, the reason (empty for volume, `API` for mute), the start date in whole seconds, two flags false. Not known: `qos` (the thread class of the caller at run time) and `originatingBundleID` (the bundle id of the calling app) | no details (`messages.rs:290`) | code: `-[MRAVEndpoint setOutputDeviceVolume:outputDevice:details:queue:completion:]`, `-[MRRequestDetails protobuf]`; not read: two of the values | not sent (Non-Goals) |
| 36 | `SET_VOLUME_MUTED` has the same details; `ADJUST_VOLUME` exists | no details (`messages.rs:377`); `ADJUST_VOLUME` is not sent | code | not sent (Non-Goals) |
| 37 | `GET_VOLUME_MUTED` has no sender. The capability query is sent only when the device supports its type | both are sent (`mrp.rs:694`) | code | stay (D9, Non-Goals) |
| 40 | Voice input is never sent | sent for Siri (`mrp.rs:1128`, `mrp.rs:266`) | code: the methods are empty | stays (D9) |
| 43 | Never sent by iOS: `GET_KEYBOARD_SESSION`, `GET_VOLUME_MUTED`, voice input, `TEXT_INPUT` | sent, or offered as a builder (`messages.rs:387`) | code | stay (D9) |
| 44 | Sent only by iOS: `GENERIC`, `SET_DISCOVERY_MODE`, hosted endpoints, group sessions and more | not sent | code | not sent (Non-Goals) |
| 45 | The AirPlay frame around an MRP message is built outside MediaRemote | 32-byte header and a property list | not read | stays (Non-Goals) |

Rows without a difference: 1, 2, 3, 6, 9, 10, 13, 19, 25, 26, 38, 39, 41 and 42.

### Device facts that must hold after this change

- tvOS 27.2 never sends `now_playing_info` in `SET_STATE`. Nothing in this change reads it.
- A new connection gets no item for a paused app in the background. The item request returns
  it (`mrp.rs:1708`). D6 changes this request, so the device check has a step for it.
- Playback calls follow the command list of the app (ADR 0020). D5 names the player of the
  same app in each command.

## Goals / Non-Goals

**Goals:**

- Over MRP, ratv sends the values and forms of the column "This change".
- No sent value is a guess. Where the read shows a value but only assumes the code path that
  leads to it, the row says "assumed", and the part can be dropped alone.
- Each group of rows can be dropped alone when the device check fails for it (see "Device
  check").
- Every call of the library gives the same result as before.
- The hot paths (the voice send, the encoders, the read of a message) allocate no more than
  today.

**Non-Goals:**

Fields with a value, or a part of a value, that the read does not show. ADR 0046 says that
ratv does not guess a value of iOS:

- `senderID` of a command (row 28c). Its format and its first part are read. Its second part
  is the bundle id of the app that calls MediaRemote, and that app was not read.
- The `details` of `SET_VOLUME` and `SET_VOLUME_MUTED` (rows 35 and 36). Eight of its ten
  fields are read. `qos` is a thread class at run time, and `originatingBundleID` is the bundle
  id of the calling app. iOS always writes `qos`, so a `details` message without it is not what
  iOS sends. The whole message is left out.
- The `label` of a queue request (row 33d). It holds the process name of the calling app.
- Field 5 `nowPlayingVisibility` of the client in a player path (row 29). iOS maps the number
  before it writes it, and the map was not read. The field is cleared.
- `cachingPolicy` 2 and the legacy flag of a queue request (row 33e). Which call the system UI
  makes was not read.
- `systemEndpointUpdates` and `subscribedPlayerPaths` of the updates request (row 22). On iOS
  they come from the clients of the daemon, which were not read. They stay false and empty.
- `supportsSystemPairing` and `allowsPairing` (row 15), and the group, cluster and AirPlay
  fields of the device info (rows 20 and 21).
- The range, the image size and the include flags of a queue request (row 34).
- The options that only a calling app sets (row 30).
- The archive form of a language option (row 31). The value types of the keys were not read,
  and the device takes the form that ratv sends.
- The command options after 92 (row 32). ratv sends none of them, so the `.proto` files do not
  change.
- The AirPlay frame (row 45).
- The error fields of the `Disconnected` message (row 8).

Messages of iOS for features that ratv does not have (ADR 0046, ADR 0018):

- `DEVICE_INFO_UPDATE` and `UPDATE_ACTIVE_SYSTEM_ENDPOINT` (row 7). iOS sends them when its
  own device info or endpoint changes. The device info of ratv never changes during a
  connection, and ratv has no endpoint.
- `GENERIC` (ping, set name), `SET_DISCOVERY_MODE`, hosted endpoints, group sessions,
  microphone connections, listening mode and conversation detection (row 44). ratv finds a dead
  connection with the AirPlay feedback requests.
- `ADJUST_VOLUME` (row 36). Relative volume waits for a device test (ADR 0041).

Other:

- A check of the last supported message type of the device before a send (rows 14 and 37). iOS
  drops a message whose type the device does not support. ratv sends it as today. A check would
  add a new way to fail for devices that work today.
- A wait for the answer to `SET_VOLUME` and `SET_VOLUME_MUTED` (D7).
- A limit for the number of clients and players that the state keeps. It has none today, and
  this change adds only a size limit per kept message (D5).
- Any change to Companion.

## Decisions

The maintainer decided on 2026-12-24:

- Mimic the differences of the device info and the header, and of the command options, the
  queue request, the volume messages and the close. Check them on a real device as the last
  step.
- Keep every message that only ratv sends.
- Send a field only when its value is known from the code. A field with a part that is not
  known is not sent.
- `keyboardUpdates` follows iOS (false). The device check tests it. When the keyboard messages
  that ratv keeps stop, it goes back to true as a named difference.
- The breaking change of the `ratv-mrp` encoders is accepted.

### D1. The device info names the client as iOS does

`messages::device_info` (`messages.rs:35`) changes these fields:

| Field | Today | New |
|-------|-------|-----|
| 5 `applicationBundleIdentifier` | `com.apple.TVRemote` | `com.apple.mediaremoted` |
| 6 `applicationBundleVersion` | "344.28" | not sent |
| 8 `lastSupportedMessageType` | 108 | 139 |
| 12 `systemMediaApplication` | `com.apple.TVMusic` | `com.apple.Music` |
| 15 `supportsExtendedMotion` | true | not set |
| 17 `sharedQueueVersion` | 2 | 3 |
| 31 `systemPodcastApplication` | not set | `com.apple.podcasts` |
| 43 `systemBooksApplication` | not set | `com.apple.iBooks` |

The other fields stay: the unique identifier, the name, the model name "iPhone", the build,
protocol version 1, the two pairing flags, `supportsACL`, `supportsSharedQueue`, the device
class and the logical device count 1.

The rule for field 12 as read: iOS sends `com.apple.sonic.music` when the setting
`SonicMusicEnabled` of the suite `com.apple.mediaremote` is on, else `com.apple.Music`. Field
31 has the same rule with `SonicPodcastsEnabled`. Field 43 is fixed. ratv sends the values of
a phone where the two settings are not set.

Field 6 is its own row group in the device check, so it can go back to "344.28" alone.

With 139, ratv says that it supports every type below 139. The generated code knows the types
up to 138. A message of a type that the task does not use is still decoded as a header and
goes to `messages()`, as today.

Edge cases: the function takes no new argument. A device that does not answer the new device
info makes the connect fail with the time limit of the step, as today (`mrp.rs:774`).

Alternative: keep `com.apple.TVRemote` and change only the other fields. Rejected: iOS has no
MRP client with that bundle id, so the mix is a client that does not exist.

### D2. The updates request asks for what iOS asks

`messages::client_updates_config` (`messages.rs:68`) sets `artworkUpdates` and
`keyboardUpdates` to false. The other flags stay: now playing, volume and output device true,
system endpoint false, no player paths.

Artwork: the library reads no artwork update message. The image id of the now playing value
comes from the metadata of the item (`player.rs:1243`), and the image itself from a queue
request (`mrp.rs:1260`).

Keyboard: the library reads no keyboard message itself. `GET_KEYBOARD_SESSION` stays (D9), and
a caller of `messages()` can read its answer and the keyboard messages of the device. With the
flag false the device may stop sending those messages. Step 7 of the device check tests this.
When the answer to `GET_KEYBOARD_SESSION` or the keyboard messages stop, `keyboardUpdates`
goes back to true and is named as a kept difference (ADR 0046: a message that only ratv sends
wins over a value of iOS).

The two flags are two row groups in the device check.

### D3. Each message has a unique identifier, and identifiers are UUIDs

Every MRP message that ratv sends gets field 85 with a new UUID as text: 36 characters in
upper case. The read shows that iOS writes a UUID here; the upper case is the documented
form of `UUIDString` of `NSUUID`, not a value seen in the read. This covers requests,
messages without an answer, button events, voice packets and the messages of the task.

A message that wants an answer gets field 2 with another new UUID in the same form. The
answers are matched by this UUID.

`ratv-mrp` does no I/O and makes no random numbers (ADR 0002), so the caller gives both texts.
The encoders take them in one struct with named fields, because two `Option<&str>` arguments
side by side are easy to swap:

- `Header { identifier, unique_identifier }` replaces the `identifier` argument of `encode`,
  `try_encode` and `encode_type`. `Header::default()` writes neither field.
- The header is written as: type, identifier, unique identifier, payload. The order that iOS
  writes was not read; protobuf readers take any order, and `Envelope::decode` does
  (`envelope.rs:32`).
- `UuidText::new(bytes)` formats 16 bytes on the stack. `Envelope::identifier_uuid` parses the
  identifier of a received message back to 16 bytes. It takes upper case, lower case and a mix
  of both, and returns `None` for any other text.

In `ratv`:

- The bytes of every UUID come from the random source that the crate already has:
  `rng::bytes::<16>()` (`crates/ratv/src/rng.rs:22`), with the version 4 and variant bits set
  as `rng::uuid_string` sets them (`rng.rs:35`). No second generator is added. The cost is one
  call to the operating system per UUID: about 50 per second while Siri sends voice packets,
  and two or three for a command. No state and no lock is needed, so every place that needs a
  UUID makes it where it is used: `queue` before it takes the outbox lock, the task for its
  own messages, and `run_command`, `refresh` and `artwork` for `commandID` and `requestID`.
- One small private type in `mrp.rs`, `RequestId`, holds the identifier of a request: it makes
  a new one, gives its text and parses the identifier of a received message. `queue`,
  `Outbox::pending`, `dispatch` and the first value wait use only this type. So the form of
  the request identifier is in one place, apart from field 85.
- `Outbox::pending` holds `(RequestId, sender)` pairs. `dispatch` (`mrp.rs:1960`) matches with
  `RequestId`. The counter `next_id` (`mrp.rs:577`) and `id_str` (`mrp.rs:705`) are removed.
- `queue` makes the identifier and returns it with the queued position. `request` writes its
  first trace line (`mrp.rs:1014`) after `queue`, and all its log lines show the UUID text in
  place of the number.
- The fixed identifiers go away. The task keeps the `RequestId` of the updates request and of
  the last item request, and the first now playing value waits for the answers with these
  identifiers (`mrp.rs:1622`). The match runs only until the first value is sent, as today.

Edge cases:

- An answer whose identifier is not a UUID matches no request. It goes to `messages()`, as an
  identifier that is not a number does today.
- Two requests at the same time: each has its own random UUID.
- Call after close, full outbox, no answer: `queue` and `request` keep their rules
  (`mrp.rs:976`, `mrp.rs:980`, `mrp.rs:1018`).
- The random source of the operating system fails: the library panics, as it does today for
  every random value (`rng.rs:9`).
- An item request that is sent a second time before the first value: only the answer to the
  last one counts. The limit of 0.5 s for the first value covers the rest.

Alternatives:

- A small generator in the library, seeded one time per connection. Rejected: more code and
  state under a lock, to save a system call that costs little next to the write of the
  message.
- Keep the numbers and add only field 85. Rejected: row 23 is a difference that the read
  shows.
- Add the unique identifier as one more `Option<&str>` argument. Rejected: easy to swap with
  the identifier.

### D4. A command carries a command id and the send options

On iOS the app that sends a command adds options before the send. ratv adds the two whose
values are known, to each command that `run_command` sends (`mrp.rs:1231`):

- `commandID` (32): a new UUID in the form of D3, made in `run_command`.
- `sendOptions` (17): 0, written as an explicit field. 0 is the value `None`. It is read in
  the code for every command except command 132, which ratv does not send. Assumed: that the
  media controls of the system UI send through that code (`MPCMediaRemoteController`).

`senderID` is not sent (Non-Goals).

The builders of `ratv-mrp` keep their results: `command` still builds a command without
options. The new `messages::resolve_command` adds the two options, each only when it is not
set, as iOS does. It needs the message as `&mut`. `run_command` is private, and each of its
callers builds a new message (`mrp.rs:1200` to `mrp.rs:1375`), so `run_command` takes the
message by value.

A message that a caller sends with `Client::request` or `Client::send` is sent as given.

Edge cases: no new argument. Call after close, full outbox, no answer and two calls at once
are the rules of `request` (`mrp.rs:1012`). A command allocates one string more than today,
the `commandID` of 36 bytes.

### D5. A command names the active player with the full path

A command of `run_command` carries `playerPath` (field 3) when an app is active. The path has
the parts that iOS sends:

- Origin: `type` 2 (`Custom`); `displayName` is the name of the device from the device info of
  the connect; `identifier` is a number that ratv makes one time per connection. The fields 4
  and 5 of the origin are not set.
- Client: the client message that the device sent for the active app.
- Player: the player message that the device sent for the active player of that app. When the
  device named no player for the app, the path has no player part: ratv sends back only what
  the device sent.

Without an active app the command has no player path, as today.

The origin identifier: iOS packs four characters into 32 bits, first character in the highest
byte. The read shows this shape, not the set of characters. ratv takes four random characters
from `A` to `Z`, `a` to `z` and `0` to `9` (`rng::bytes`). Such a value is never 0 and is a
positive 32-bit integer. Assumed: an Apple TV is not a "companion" device, which would get the
fixed identifier `CMPN`.

**What the state keeps.** Today it keeps only the bundle id and display name of a client and
the identifier of a player (`player.rs:1000`, `player.rs:805`). New: each kept client holds a
client message, and each kept player a player message, built from what the device sent:

- A later message for the same bundle id or player id replaces a kept field only when it
  carries that field, as `client_mut` does for the display name today (`player.rs:1300`). A
  repeated field (field 8 of a client, field 5 of a player) is replaced as a whole when the
  later message has at least one entry. So a path with only a bundle id does not erase the
  fields of a full client message. Which message wins on iOS was not read; this merge is the
  choice of ratv.
- Cleared in the incoming message first, before the merge (so a later process id of 0 does
  not erase a kept 42), so that the kept message has only what iOS writes: field 9 of a
  client and field 3 of a player (iOS writes neither); field 1 of a client when it is 0 or
  less; field 4 of a client when it is 0; field 4 of a player when it is 0. Field 5 of a
  client (`nowPlayingVisibility`) is always cleared: iOS maps its number before it writes it,
  and the map was not read (Non-Goals).
- A player message without an identifier is not kept. The state of such a player is kept as
  today under the default id (`player.rs:17`), and the path then has no player part.
- Bound for the memory of the state: when the kept message is more than 4096 bytes after
  encoding, after the merge, it is cut to what the state keeps today: the bundle id and the
  display name of a client, the identifier of a player. These strings are bounded as today,
  by the 4 MiB limit of the data stream message that carried them. The number of clients and
  players is as today. The rule stays next to the path bound, because the two bound different
  things: without it the state would keep up to ten fields per client, each up to the size of
  a data stream message, where it keeps two strings today. The size is computed only when a
  message changed a kept field.

**How the path gets into a message.** The path is encoded one time, when it changes, and the
bytes are kept. A command is encoded without the path, and the encoder appends the kept bytes
as the `playerPath` field of the command: tag, length, bytes. Protobuf takes fields in any
order, so the result decodes to the same message as a command with the field set. A command
allocates nothing for the path.

- `ratv-mrp`: `PlayerPathBytes::new(origin_name, origin_identifier, player)` builds the path
  and encodes it. It computes the encoded length before it encodes, and returns `None` when
  that is more than `MAX_PLAYER_PATH_LEN`, 12 288 bytes (3 times 4096). It does the first
  clone of its bytes itself, so no command pays for the move to shared storage. The fields 2
  and 3 of the origin are always written, also for an empty name and for the identifier 0. This is the one bound for what is sent: a path over it is not
  kept, and commands and queue requests then carry no path, as without an app. A device name
  or a cut message with a very long string ends here.
- `ratv-mrp`: `try_encode_with_path`, next to `try_encode` in `envelope.rs`, takes the bytes
  and appends them. The trait `PathPayload` names the field number: 3 for
  `SendCommandMessage`, 14 for `PlaybackQueueRequestMessage`. Its method `has_player_path`
  says if the message has its own `player_path`; then the bytes are not appended: the message
  of the caller wins. The appended field (tag, length, bytes) is added to the length of the
  payload, so the length of the payload, the length of the message and the frame prefix all
  count it.
- `ratv-mrp`: `NowPlayingState::active_player` gives the kept client and player messages.
  `NowPlayingState::active_player_version` gives a number that changes each time the active
  app, its active player, or a kept field of one of the two changes. A message that changes
  none of them leaves the number as it is.
- `ratv`, the task: at connect and one time per read, before `publish` (`mrp.rs:1929`), it
  compares the version with the one of the last build. Only when it differs it builds new
  `PlayerPathBytes` and stores them in `Shared`, next to the output UID (`mrp.rs:611`). The
  store comes before `publish`, so a caller that sees a new now playing value also gets the
  path of that value.
- `ratv`, a command: `run_command` takes the path lock, clones the bytes (a reference count,
  no allocation) and releases the lock. Then `queue` takes the outbox lock. `run_command`,
  `refresh` and `artwork` use a private variant of `request` and `queue` for a `PathPayload`,
  which shares its inner part with them; the public `request` and `send` never append a
  path. The two locks are
  never held at the same time, so there is no lock order to keep. The task does the same in
  the other direction: it never holds the outbox lock while it stores a path.

Edge cases:

- The active player changes close to a call: the path is never older than the now playing
  value that the caller saw, because it is stored before that value is published. It can be
  newer; then the command goes to the player that is active now, as a command without a path
  does today.
- The player does not exist anymore: the device answers with an error or a command result, and
  the call fails as today (`mrp.rs:1242`).
- Two calls at once: each clones the kept bytes under the path lock.
- A device info with an empty name: the origin has an empty display name, as iOS would write
  the name it got.
- A later device info with another name: the origin keeps the name of the connect, because
  iOS makes the origin one time.
- A path over the bound: no path is kept; a later change of the active player is tried again.

Alternative: clone a stored `PlayerPath` message into each command. Rejected: about 5 to 12
allocations per command and per queue request.

### D6. Each queue request carries the fields of iOS

- `playback_queue_item` (`messages.rs:487`) and `playback_queue_details` (`messages.rs:499`)
  set field 13 `returnContentItemAssetsInUserCompletion` to true, as `playback_queue_request`
  does (`messages.rs:397`).
- Each queue request gets `requestID` (field 11): a new UUID in the form of D3, another one
  than the identifier and the unique identifier of the message. The caller of the builder
  sets it.
- Each queue request gets `playerPath` (field 14): the kept bytes of D5, appended by
  `try_encode_with_path`. Without kept bytes the field is not set.
- Field 15 `cachingPolicy` and field 17 `isLegacyNowPlayingInfoRequest` are not sent. iOS
  writes them only on some calls (row 33e), and which call the system UI makes was not read.
  Assumed: it makes a plain request, which has neither. Field 16 is not sent (Non-Goals).

This holds for the requests of the task (`mrp.rs:1697`), `refresh` (`mrp.rs:898`) and
`artwork` (`mrp.rs:1260`). The task uses the bytes that it built last. The item request for a
paused app in the background names that app: `player_without_item` returns the active player
(`player.rs:1181`).

Edge cases: no new argument. The answers are read as today. A queue request of the task is at
most some hundred bytes plus the path bound, far below the 4 MiB limit, so its encode needs no
size check (`mrp.rs:1701`). An answer that is larger because of field 13 is still bounded by
the 4 MiB limit of a data stream message (`mrp-connection`); a larger message ends the
connection, as today.

### D7. Volume and mute messages ask for an answer

`set_volume`, `set_muted` and `set_output_volume` (`mrp.rs:1274`, `mrp.rs:1297`, `mrp.rs:1381`)
send their message with an identifier (D3). They do not wait for the answer and do not
register it. `Ok` still means that the message was queued. An answer goes to `messages()`.

The messages get no `details` (Non-Goals). The output UID is sent as today. iOS sends the UID
of the target output device when the call names one, and none for a call for the whole
endpoint; ratv always names the device.

Today the device sends no answer, and the message has no identifier. If the calls waited, a
device that still sends no answer would make each call fail with `Error::NoAnswer` after the
time limit. The device check notes if an answer comes. A wait can be added later with that
result.

Edge cases: a level that is not valid, a closed connection, no output UID and a full outbox
keep their rules (`mrp.rs:1275`, `mrp.rs:1282`, `mrp.rs:1411`, `mrp.rs:980`). An error answer
is not returned to the caller, as today.

### D8. The close says that the client leaves

When `close` is called or the last clone is dropped, the task writes the rest of the outbox,
then `SET_CONNECTION_STATE` with the state `Disconnected` (3), then TEARDOWN (`mrp.rs:1943`,
`mrp.rs:1949`). The message has a unique identifier, no identifier and no error fields. New
builder: `messages::disconnected`.

- It is written by the task, after the outbox, so it does not depend on the outbox limit.
- It is part of the same write as the rest of the outbox, with the same write limit. The time
  limits of `close` do not change.
- A connection that ends with an error sends no such message.
- A connect that fails before `Connected` was sent sends no such message (`mrp.rs:783`).
- `close` on two clones at the same time: one task closes one time.

### D9. Messages that only ratv sends stay

The maintainer keeps every message that only ratv sends. These are named differences:

| Message | Where | Why it stays |
|---------|-------|--------------|
| `REGISTER_VOICE_INPUT_DEVICE`, `SEND_VOICE_INPUT` | `mrp.rs:1128`, `mrp.rs:266` | Siri over MRP. iOS 27.3.1 has no sender; tvOS 26.6.1 and 27.3 still hear the audio |
| `GET_KEYBOARD_SESSION` | `mrp.rs:805` | the keyboard state for callers of `messages()` |
| `GET_VOLUME_MUTED` | `mrp.rs:696` | the mute state of `Volume` |
| `GET_VOLUME` and the capability query at connect and after a change of the output UID | `mrp.rs:812`, `mrp.rs:1720` | iOS asks when a client asks. ratv is the client, and `Volume` needs the values |
| `TEXT_INPUT` builder | `messages.rs:387` | offered to callers of `ratv-mrp`; the library does not send it |

When one of these messages stops working on a real device because of a value of D1 to D8, the
message stays and that value is dropped (ADR 0046).

## Public API

`ratv-mrp`, **BREAKING**: the encoders take a `Header`.

```rust
/// Header fields of a message to send.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Header<'a> {
    /// Set for a request that expects a response.
    pub identifier: Option<&'a str>,
    /// Unique id of the message. iOS sends a UUID in upper case.
    pub unique_identifier: Option<&'a str>,
}

pub fn encode<P: Payload>(payload: &P, header: Header<'_>, out: &mut BytesMut);
pub fn try_encode<P: Payload>(
    payload: &P,
    header: Header<'_>,
    max: usize,
    out: &mut BytesMut,
) -> Result<(), usize>;
pub fn encode_type(kind: proto::protocol_message::Type, header: Header<'_>, out: &mut BytesMut);
```

`ratv-mrp`, new:

```rust
/// A UUID as text: 36 characters, upper case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UuidText([u8; 36]);

impl UuidText {
    #[must_use]
    pub fn new(bytes: [u8; 16]) -> Self;
    #[must_use]
    pub fn as_str(&self) -> &str;
}

impl Envelope {
    /// The request identifier as UUID bytes. `None` if it is not a UUID.
    #[must_use]
    pub fn identifier_uuid(&self) -> Option<[u8; 16]>;
}

/// The active player of the active app, as the device named it.
/// Only `NowPlayingState::active_player` makes this value.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ActivePlayer<'a> {
    /// Client message of the app.
    pub client: &'a NowPlayingClient,
    /// Player message. `None` if the device named no player.
    pub player: Option<&'a NowPlayingPlayer>,
}

impl NowPlayingState {
    /// The active app and its active player. `None` without an active app.
    #[must_use]
    pub fn active_player(&self) -> Option<ActivePlayer<'_>>;
    /// Changes when the result of `active_player` changes.
    #[must_use]
    pub fn active_player_version(&self) -> u64;
}

/// Largest encoded player path that is sent.
pub const MAX_PLAYER_PATH_LEN: usize = 12_288;

/// An encoded `PlayerPath`, as iOS sends it. Cheap to clone.
/// `Debug` shows only the length.
#[derive(Clone, PartialEq, Eq)]
pub struct PlayerPathBytes(Bytes);

impl fmt::Debug for PlayerPathBytes { /* length only */ }

impl PlayerPathBytes {
    /// Origin of type 2 with the name of the device and an identifier that
    /// is fixed for one connection, then the client and the player.
    /// `None` if the result is over `MAX_PLAYER_PATH_LEN`.
    #[must_use]
    pub fn new(origin_name: &str, origin_identifier: i32, player: ActivePlayer<'_>) -> Option<Self>;
    #[must_use]
    pub fn as_bytes(&self) -> &[u8];
}

/// A message with a `playerPath` field.
pub trait PathPayload: Payload {
    /// Field number of `playerPath`.
    const PLAYER_PATH_FIELD: u32;
    /// True if the message has its own `playerPath`.
    fn has_player_path(&self) -> bool;
}
// Implemented for `SendCommandMessage` (3) and `PlaybackQueueRequestMessage` (14).

/// Like `try_encode`. Appends `path` as the `playerPath` field of the
/// payload, unless the payload has its own.
pub fn try_encode_with_path<P: PathPayload>(
    payload: &P,
    header: Header<'_>,
    path: Option<&PlayerPathBytes>,
    max: usize,
    out: &mut BytesMut,
) -> Result<(), usize>;

pub mod messages {
    /// Tells the device that the client leaves.
    #[must_use]
    pub const fn disconnected() -> SetConnectionStateMessage;
    /// Adds `commandID` and `sendOptions` 0 where they are not set.
    pub fn resolve_command(msg: &mut SendCommandMessage, command_id: &str);
}
```

Usage:

```rust
let id = UuidText::new(request_bytes);
let unique = UuidText::new(message_bytes);
let header = Header {
    identifier: Some(id.as_str()),
    unique_identifier: Some(unique.as_str()),
};
let mut msg = messages::command(Command::Play);
messages::resolve_command(&mut msg, UuidText::new(command_bytes).as_str());
let path = state
    .active_player()
    .and_then(|p| PlayerPathBytes::new(device_name, origin_identifier, p));
try_encode_with_path(&msg, header, path.as_ref(), usize::MAX, &mut out)?;
```

`ratv`: no item of the public API changes. `mrp::Client::request` and `send` keep their
signatures. Private: `run_command` takes its message by value.

Changed values of existing builders (not breaking, but visible on the wire): `device_info`,
`client_updates_config`, `playback_queue_item`, `playback_queue_details`.

## Bounds

- A header grows by 39 bytes for the unique identifier, and a request by 35 bytes more than a
  one-digit number takes today. The outbox limit of 1 MiB and the message limit of 4 MiB count
  these bytes. No limit changes.
- `Outbox::pending` holds 16 bytes per waiting request in place of 4. Entries whose caller is
  gone are removed at each new request, as today (`mrp.rs:985`). The identifiers of the volume
  messages and of the task are never put into it.
- The encoded player path: at most 12 288 bytes (`MAX_PLAYER_PATH_LEN`). A longer one is not
  kept and not sent. So a command or a queue request grows by at most 12 288 bytes, plus 3
  bytes for the tag and length of the field and up to about 2 bytes in the two outer lengths. One path is kept per connection.
- A kept client or player message in the state: at most 4096 bytes after encoding, measured
  after the merge. A longer one is cut to the strings that the state keeps today, which are
  bounded as today by the 4 MiB limit of the message that carried them. This rule bounds the
  memory of the state; the path bound above bounds what is sent. One message per kept client
  and one per kept player.
- The `Disconnected` message: one message of about 47 bytes in the last write. The write limit
  and the 1 s limit of TEARDOWN and the close stay.
- No new wait. `set_volume` and `set_muted` do not wait for the answer that they ask for.

## Hot paths

- The voice send (`mrp.rs:266`): one call for 16 random bytes and one format on the stack per
  packet, no allocation. The tests `siri_pcm_allocations` (`crates/ratv/tests/mrp.rs:718`) and
  `apple_tv_siri_send_allocations` (`crates/ratv/tests/mrp.rs:782`) must still pass.
- The encoders: `encode_into_used_buffer` and `try_encode_into_used_buffer`
  (`crates/ratv-mrp/tests/allocations.rs:39`, `allocations.rs:52`) measure an encode with both
  header fields and assert the bytes (ADR 0037). A new test measures `try_encode_with_path`
  into a used buffer: 0 allocations.
- A command: one allocation more than today, the `commandID` string. The path adds none. A
  new allocation test measures `command(Play)` with an active app against the fake device: a
  fixed maximum, the same number as without an active app plus 0, and the effect is asserted
  (the device got `Play` with the path).
- A queue request of a caller: one allocation more than today, the `requestID` string.
- The read of a message: `dispatch` parses 36 characters in place of a number, without an
  allocation. The merge of a client or player message that changes no kept field adds no
  allocation to the decode of the message (which allocates one string per text field, as
  today) and leaves `active_player_version` as it is; the test `now_playing_state_update`
  (`allocations.rs:99`) must still pass. The compare of the version runs one time per read; a
  new path is encoded only when the version differs (two allocations: the buffer, and its
  shared storage at the first clone, which `PlayerPathBytes::new` does itself).

## Risks / Trade-offs

Failure Mode Analysis (the wire codec, the connection and its close, Siri audio streaming, the
public API of `ratv-mrp`, hot paths):

- [The device treats a client that names itself as `mediaremoted` in another way: it refuses
  the connect, sends other messages, or stops a feature] → The device check covers the
  connect, now playing updates, each command family, volume and Siri over MRP, before and
  after the change. A value that breaks a step is dropped alone (see "Device check").
- [iOS 27.3.1 never sends voice input, so the device refuses voice from a client with the new
  identity] → The device check holds Siri over MRP with a spoken question. When it fails, the
  value of D1 that causes it is dropped, and the voice messages stay (D9).
- [With last supported type 139 or shared queue version 3 the device sends messages or queue
  forms that ratv does not read, and now playing loses data] → The check compares the now
  playing value and the list of received message types with a run of the code before the
  change.
- [The device sends a request of a new type and waits for an answer that ratv never gives] →
  The check logs each received message that has an identifier and gets no answer, and notes a
  stall or a close of the device.
- [`artworkUpdates` false stops the image id from changing] → The check changes the item and
  reads `artwork_id` and `artwork`.
- [`keyboardUpdates` false stops the keyboard messages] → Step 7 of the check. The flag then
  goes back to true (D2).
- [The player path sends a command or a queue request to the wrong player, or the device
  refuses the origin that ratv makes] → The check runs each command family in three apps, and
  the item request for a paused app in the background. D5 and the path of D6 can be dropped
  alone.
- [The client message that ratv sends back differs from the one that iOS would store, because
  ratv merges fields] → The same check. The merge only adds fields that the device sent for
  that bundle id.
- [A client or player message of the device is very large and is stored for each client, or
  the device name is very long, and each command carries it] → The 4096 byte rule for a kept
  message and the 12 288 byte bound of the path (D5). Unit tests and a fuzz assert.
- [The appended path bytes give another message than a command with the field set] → Unit
  tests decode the result with the generated types; the fuzz target compares both forms.
- [A caller sees a new app in the now playing value and its command still carries the old
  path] → The path is stored before `publish` (D5).
- [The path adds allocations to each command] → The kept bytes are cloned by reference count.
  Allocation test for `command(Play)` with an active app.
- [Field 13 on the details request makes the answer much larger, up to the 4 MiB limit] → The
  check logs the size of each queue answer before and after. Field 13 can be dropped alone.
- [`sendOptions` 0 is right for the code path that was read, but the system UI uses another
  path] → Named as assumed. It can be dropped alone (group E).
- [The device answers `SET_VOLUME` now, and the answer of an error is lost] → As today: the
  call never returned a device error. The check notes the answers.
- [The `Disconnected` message makes the device refuse or delay the next connect] → The check
  closes and connects again at once, five times.
- [Two requests get the same UUID] → Each UUID is 122 random bits from the operating system.
  Unit test: 10 000 UUIDs are all different.
- [An answer is not matched because the device changes the case of the identifier] →
  `identifier_uuid` takes both cases. Unit test.
- [The first now playing value waits the full 0.5 s because the stored UUID of the updates
  request does not match] → Unit tests of `first_ready` with UUID identifiers
  (`mrp.rs:2070`).
- [A caller of `ratv-mrp` passes the two header texts in the wrong order] → Named fields in
  `Header`.
- [The new header bytes add an allocation to the voice send, or the kept messages add one to
  the read of an update] → The allocation tests above.
- [The player path holds the name of the device and what the device said about its apps] → It
  goes only back to that device. The sent path is not logged: it is appended after the fields
  of the message, and the log of a sent message shows only those fields (`mrp.rs:968`).

## Order

No requirement of this change is also changed by an earlier change of the same series
(`companion-session-as-iphone-remote`, `keys-as-iphone-remote`, `touch-as-iphone-remote`,
`text-input-as-iphone-remote`, `media-control-as-iphone-remote`, `apps-as-iphone-remote`,
`captions-toggle`). Those changes are about Companion, except "The Mute key over MRP" of
`keys-as-iphone-remote`, which this change does not touch.

Two capabilities are shared with them, with other requirements:

- `volume-and-outputs`: `media-control-as-iphone-remote` changes "Set the volume", "Companion
  volume" and "Companion volume messages of the protocol crate". This change modifies "Mute"
  and adds one requirement.
- `playback-control`: `media-control-as-iphone-remote` changes and adds Companion requirements,
  and `captions-toggle` adds requirements. This change only adds requirements, with other
  titles.

The first task checks the modified titles against the living specs at the start and again
right before the commit, because some of those changes are not archived yet.

## Migration Plan

Verification target: unit tests in `ratv-mrp` and `ratv`; tests against the fake MRP device in
`crates/ratv/tests`; the allocation tests of the encoders, of the state update, of a command
and of the voice send; the `mrp` fuzz target; a test with a real Apple TV on tvOS 27.3 or later. Built
with the feature sets of the project context; the changed code needs `mrp`, and the PCM voice
test needs `opus`.

Fuzz: `Envelope::identifier_uuid` is a new parser of device data, and the state keeps more of
the client and player messages. `fuzz/fuzz_targets/mrp.rs` calls `identifier_uuid` for each
message and checks that `UuidText` of the result is the identifier in upper case. It calls
`active_player` and checks the rules of the kept messages (the cleared fields, the 4096 byte
rule). It builds `PlayerPathBytes`, checks the bound, and checks that a command and a queue
request with the appended bytes decode to the same message as with the field set.
`fuzz/fuzz_targets/archive.rs` only gets the new `encode` argument.

Callers of `ratv-mrp`: replace `Some(id)` by `Header { identifier: Some(id), ..Default::default() }`
and `None` by `Header::default()`. Callers of `ratv` change nothing.

Rollback: revert the commit. No stored data changes.

### The `.proto` files and their license

This change edits no `.proto` file and does not run `proto-gen` to new output: fields 85 of
the header, 17 and 32 of the command options, 3 of the command, 11, 13 and 14 of the queue
request, the origin, client and player messages, 31 and 43 of the device info and state 3 of
`SET_CONNECTION_STATE` are in the files today. The files come from bunatv under the MIT
license (`crates/ratv-mrp/LICENSE-MIT-bunatv`, ADR 0029). The license file is not touched.

When a later read adds a field (for example a command option after 92), it goes into the
`.proto` file by hand with a comment that names tvOS or iOS MediaRemote as its source
(`crates/ratv-mrp/proto/README.md`, ADR 0013). The bunatv license still covers the files and
the generated code.

### Device check

The check is the last step before the commit. The maintainer is asked before each run. A
guided script runs it: it sends each command itself, logs each with its time, and asks what
was seen on the screen only where no command can tell.

It runs two times with the same steps: first with the code before this change (the baseline),
then with the change. The results are compared step by step.

Steps:

1. Connect: time to the device info; the first now playing value; no close in 10 minutes
   without a call; the types of all received messages; each received message with an
   identifier that gets no answer.
2. Now playing: start an item in the TV app, Music and one app of another company; title,
   state, position, command list, image id and `artwork` for each; change the item; pause and
   play.
3. A paused app in the background: pause an item, press Home, close the connection, connect
   again; the item is in the first now playing value.
4. Commands, in each of the three apps: play, pause, next, previous, seek, skip forward and
   back, playback rate, shuffle and repeat (Music), audio language and subtitles (TV app), an
   item of the queue (Music), rating or like when the app lists it. Each result is compared
   with the baseline.
5. Volume: `set_volume`, `set_muted` on and off, and the `Volume` value after each; note each
   answer of the device to `SET_VOLUME` and `SET_VOLUME_MUTED`.
6. Siri over MRP: a hold with a spoken question, with `send` and with `push_pcm`; Siri
   answers.
7. Keyboard: note the answer to `GET_KEYBOARD_SESSION`; move the focus to a text field, type
   with the remote of the device, and leave the field; note the keyboard messages in
   `messages()`. They must be the same kinds as in the baseline.
8. Close: `close`, then connect again at once, five times; then drop the last clone and
   connect again.
9. Sizes: the largest received message, and the size of each queue answer. This step is a
   note only; it cannot fail. The sizes go into the results, and a queue answer that is much
   larger than in the baseline is named in the pull request.

The row groups. Each group is built so that it can be turned back alone:

| Group | Rows | Decision | Dropped means | Tried first for a failure in step |
|-------|------|----------|---------------|-----------------------------------|
| A1 | 11, 14, 16, 17, 18 | D1 | the field that fails keeps its value of today | 1, 6 |
| A2 | 12 | D1 | field 6 is sent as "344.28" | none; second for 1 and 6 |
| B1 | 22 (artwork) | D2 | `artworkUpdates` stays true | none; see the orders below |
| B2 | 22 (keyboard) | D2 | `keyboardUpdates` stays true | 7 |
| C | 29 | D5 | commands carry no player path | 4 |
| D | 33a, 33b, 33c | D6 | the part that fails is not sent | 2, 3 |
| E | 28a, 28b | D4 | the option that fails is not sent | none; second for 4 |
| F | 27 | D7 | volume and mute messages carry no identifier | 5 |
| G | 8 | D8 | no `Disconnected` message | 8 |
| H | 23, 24 | D3 | field 85, or the UUID identifier, is not sent | none; always last |

How a failed step is handled:

1. Only a step that passes in the baseline and fails with the change counts. Step 9 cannot
   fail.
2. Turn back one whole group in the working tree and run only the failed step again. When the
   step still fails, turn the group on again and try the next group. The order for each step:
   - step 1 and step 6: A1, A2, B1, B2, C, D, E, F, G, H;
   - step 2 and step 3: D, C, B1, E, A1, A2, H;
   - step 4: C, E, D, B1, A1, A2, H;
   - step 5: F, A1, A2, H;
   - step 7: B2, A1, A2, H;
   - step 8: G, A1, A2, H.
3. When the step passes with a whole group turned back, and the group has more than one part
   (A1 has seven fields, D three parts, E two options, H two parts), turn the group on again
   and turn back one part at a time, to find the part that fails. Only that part is dropped.
   When no single part fixes the step, the whole group is dropped.
4. Before each new trial every group that was tried and did not fix the step is on again.
   When no group of the list fixes the step, try the other groups in the order of the table,
   with group H last. When none fixes it, stop and ask the maintainer.
5. Group H has two parts that turn back by a local edit each. Field 85: the places that fill
   `Header::unique_identifier` in `mrp.rs` give `None`. The UUID identifier of row 23: the
   private type `RequestId` (D3) goes back to a counter with a number as text; the code that
   uses the type does not change. Field 85 is tried first.

What a drop leaves:

- Groups A1, A2, B1, B2 and part 33a of D are values of `ratv-mrp` builders (`device_info`,
  `client_updates_config`, `playback_queue_item`, `playback_queue_details`). A drop changes
  the value in the builder and its unit test.
- The new items of `ratv-mrp` stay when the group that uses them in `ratv` is dropped:
  `Header`, `UuidText`, `identifier_uuid`, `disconnected`. Only what `ratv` sends changes.
- Group E: when one option is dropped, `resolve_command` no longer sets it. When both are
  dropped, `resolve_command`, its requirement and its unit tests are removed.
- Group C without part 33c of D, or 33c without C: the kept messages, the kept path bytes and
  the items for the path stay, because the other part still uses them. The requirement "The
  player path names the active player as the device named it" (`mrp-now-playing`) stays; only
  the requirement of the dropped part is removed.
- Group C and part 33c both dropped: nothing uses the path. Then the kept client and player
  messages in the state, the kept bytes in `Shared`, `ActivePlayer`, `active_player`,
  `active_player_version`, `PlayerPathBytes`, `MAX_PLAYER_PATH_LEN`, `PathPayload` and
  `try_encode_with_path` are removed, with their requirements, tests and fuzz asserts.
- The origin identifier and the merge of client fields are parts of the path. They are
  dropped only together with it.
- The spec delta of a dropped group is removed. For a part drop it is changed to what is
  still sent. For group F the modified "Mute" requirement goes back to the living text. The
  tests follow the spec delta.
- A drop also updates: this file (the kept difference with the result of the check, and the
  comparison table), proposal.md "What Changes", the notes of adr.md, the `CHANGELOG.md`
  entries, the README notes and the rustdoc of the calls that changed.
- A drop is followed by a full review round before the commit. The pull request names each
  dropped row (ADR 0019, ADR 0046).

The pull request names the Apple TV model and the tvOS version.

### Device check results

Device: Apple TV 4K (AppleTV18,1) with tvOS 27.3 (the build was not noted). The sound went to
a receiver that the Apple TV controls over HDMI-CEC. The apps were the TV app, Music and HBO Max. Both runs used an idle time of
60 s in step 1, as the maintainer decided. With the change, the two long connections of the
run stayed open for 6 and 7 minutes while calls were made.

No step that passes in the baseline fails with the change. No row group was dropped.

| Step | Baseline | Change |
|------|----------|--------|
| 1 Connect | first value after about 0.2 s; no close | first value after about 0.1 s; no close. The device answers `GET_VOLUME_MUTED` (the baseline run got no answer to it) |
| 2 Now playing | item, image and queue answer in Music and HBO Max; pause and play act | the same, also in the TV app. `artwork` returns the image, and the device still sends `UPDATE_CONTENT_ITEM_ARTWORK` |
| 3 Paused app in the background | the paused item is in the first value | the same |
| 4 Commands | TV app: pause, play, seek, skip, rate and languages act; next and previous get no answer. Music: pause, play, skip act | TV app: the same results. Music: pause, play, next, previous, seek, skip, shuffle, repeat and the queue item act. HBO Max: pause, play, seek and skip act; next and previous fail with status 404, as next does in the baseline |
| 5 Volume | no change of the volume, no mute, no answer of the device | no change of the volume and no mute. The device answers each `SET_VOLUME` and `SET_VOLUME_MUTED` with a message of the generic type and the error code 37 (volume control needs a picked or remote controllable endpoint) |
| 6 Siri | answers with `push_pcm`; no note for `send` | answers with `send` and with `push_pcm` |
| 7 Keyboard | `GET_KEYBOARD_SESSION` is answered; no keyboard message while letters are typed with the remote | the same |
| 8 Close | five closes and connects and one drop; each connect gets its first value | the same |
| 9 Sizes | largest message 152 730 bytes | largest message 147 992 bytes; the queue answers have the same sizes for the same items |

Not tested: 10 minutes without a call with the change; a second tvOS version; the baseline for commands in an app of another company and
for now playing in the TV app (the baseline run had other apps in front in those parts); the
volume and mute calls with another volume control mode (IR, speakers over the network);
whether the device uses the player path, the
`commandID` or the `Disconnected` state (the results are the same with and without them).

## Open Questions

None.
