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
