# Protocol notes

Details of the messages that ratv sends. You do not need them to use the library. They help when
you compare ratv with a capture, or work on the protocol code.

The user docs are in the [README](../crates/ratv/README.md). Test results are in
[device-notes.md](device-notes.md).

## Companion media control

Companion media control has two forms:

- The status form uses the requests `FetchMediaControlStatus` and `MediaControlCommand` and the
  event `MediaControlStatus`. It is used when the TV answers `FetchMediaControlStatus` without an
  error during connect.
- The legacy form is used in all other cases. It sends commands as `_mcc` requests and gets the
  flags from `_iMC` events.

The form is set at connect and does not change while the connection is open. `refresh` asks for
the flags in the form in use and does not wait for them.

How `volume` and `set_volume` were tested is in [device-notes.md](device-notes.md#not-tested).

What a user sees of this is in the README, see
[Connections](../crates/ratv/README.md#connections).

## Siri over Companion

Over Companion, ratv sends what the iPhone remote sends:

- `start_siri` clicks and presses the Siri key and starts the Siri session. `finish` and the drop
  of `Siri` release the key and stop the session.
- `start_siri` does not wait for the answer to the session start.
- When the TV stops listening, it sends a request that the iPhone remote does not handle. ratv
  answers it with the error of a request without a handler, in the form that tvOS 27.3 uses
  when it answers an unknown request. The session continues.
- When Companion reported that the TV is asleep, `start_siri` only clicks, presses and releases
  the Siri key, and fails with `Error::SiriAsleep`.

What a user sees of this is in the README, see [Siri](../crates/ratv/README.md#siri).

## MRP compared with iOS

MRP follows the media remote service of iOS (`mediaremoted`): the device info, the updates
request, the identifiers of each message, the options and the player path of a command, the
fields of a queue request and the `Disconnected` state at close. The iOS side is known from a
read of the code of iOS 27.3.1, not from a capture.

The differences that stay:

- Fields that iOS sends and ratv does not: `senderID` of a command, the `details` of a volume or
  mute message, the `label` of a queue request, and the visibility field of the client in a
  player path.
- The client and the player of a player path are the messages that the device sent. ratv merges
  them: a later message replaces only the fields that it carries. A merged message of more than
  4096 bytes is cut to the bundle id and the display name (client) or to the identifier (player).
- Messages that only ratv sends: the voice input messages of Siri, `GET_KEYBOARD_SESSION`,
  `GET_VOLUME_MUTED`, and `GET_VOLUME` and the volume capability query at connect and after a
  change of the output device.
- Values that are based on an assumed code path of iOS: `sendOptions` 0, the origin identifier of
  a device that is not a companion (four random characters), and a queue request without a
  caching policy.

## Apple Music queue over MRP

`play_apple_music_songs` sends `SendCommandMessage` requests. The form of the first two comes
from a public capture of iOS 27 that sends to tvOS 27 (pull request 227 of
`unfoldedcircle/integration-appletv`). What the device did with them is in
[device-notes.md](device-notes.md#apple-music-songs).

1. `PrepareForSetQueue` (58), with no option of its own.
2. `SetPlaybackQueue` (48) with the queue data in `systemAppPlaybackQueueData` (field 15 of the
   options).
3. Only with a start index: `PlayItemInPlaybackQueue` (57) with `playbackQueueOffset`, one or
   more times. The offset counts from the current item, which is the first song after step 2.
4. Only with a start index: `Play`.

Each command has a new `commandID` and a player path that holds only a client with the bundle
identifier `com.apple.TVMusic`. The commands 1 and 2 have `sendOptions` 1, as in the capture.
The commands 3 and 4 have `sendOptions` 0. Their player path is a choice of ratv, not a value
from a capture.

The queue data is a binary property list:

| Key | Value |
| --- | --- |
| `PQty` | 7 |
| `PQci` | `com.apple.music.playbackqueue.tracklist` |
| `PQcd` | The track list, as data |
| `PQfn` | `library` |
| `PQri` | 0 |
| `PQip` | True: the device starts playback. False: the Music app is paused on the first song. |

The track list is a protobuf message with no known `.proto` type:

- Field 2, the section:
  - `1: 1`.
  - Field 2, only with an album id: `{1: 1, 2: <album id>}`.
  - Field 3, one for each song, in play order:
    `{1: 1, 2: {1: 1, 3: <song id>, 4: <song id>, 5: 0, 6: 0}, 3: 0}`.
  - `4: "library"`.
- `4: 0`, `5: 1`, `6: 1` and `7`, a double with the value 4.0.

What is not known:

- The meaning of the fields with fixed values. Other values in the fields 4, 5 and 6 of the track
  list did not change the start song.
- What `PrepareForSetQueue` does on the device.
- Field 1 of the track list in the capture. It holds the account, the device id and a token of
  the iPhone. ratv does not send it, and the device played the songs without it.
- `systemAppPlaybackQueue` (field 78 of the options). ratv does not send it.
