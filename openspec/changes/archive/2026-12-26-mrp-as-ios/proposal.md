# Proposal

## Why

Over MRP, ratv names itself as the TV Remote app of the iPhone and sends some messages in
another form than iOS does. On iOS, the buttons of the remote do not use MRP. The MRP client of
iOS is the daemon `mediaremoted`. A code read of iOS 27.3.1 found differences in the device
info, in the header of each message, in the options of a command, in the queue request, in the
volume messages and in the close.

The Apple TV is built and tested against `mediaremoted`. A client that names itself in another
way, or that sends another form, can stop working with any tvOS update. The maintainer decided
on 2026-12-24 to remove these differences for protocol correctness
([ADR 0046](../../../docs/adr/0046-mrp-follows-the-ios-mediaremoted.md)), and to check the
result on a real Apple TV as the last step.

No user reported a fault. No call of the library is expected to behave in another way.

## What Changes

MRP only. Companion does not change.

A field is sent only when the code read shows its value. A field with a part that is not known
is not sent.

- `DEVICE_INFO` names the client as iOS does: bundle id `com.apple.mediaremoted`, no bundle
  version, last supported message type 139, system media app `com.apple.Music`, podcast app
  `com.apple.podcasts`, books app `com.apple.iBooks`, shared queue version 3, and no
  `supportsExtendedMotion`.
- `CLIENT_UPDATES_CONFIG` does not ask for artwork updates or keyboard updates. When the device
  check shows that the keyboard messages stop, the keyboard flag stays on.
- Each MRP message carries a unique identifier (field 85 of the header), a UUID in upper case.
- The identifier of a request (field 2) is a UUID in upper case, not a number or a fixed word.
- A playback command carries `commandID` (a UUID) and `sendOptions` 0 in its options, and the
  path of the active player: an origin, and the client and player messages that the device
  sent. The path is encoded one time when it changes; a command allocates nothing for it. A
  path of more than 12 288 bytes is not sent.
- Each playback queue request carries `returnContentItemAssetsInUserCompletion` true, a
  `requestID` (a UUID) and the same player path.
- `SET_VOLUME` and `SET_VOLUME_MUTED` carry an identifier, so the device can answer. The calls
  do not wait for the answer.
- `close`, and the drop of the last clone, send `SET_CONNECTION_STATE` with the state
  `Disconnected` before TEARDOWN.
- The MRP state keeps the client and player messages of the device. One that is more than
  4096 bytes after encoding is cut to its identifier (and display name, for a client).
- **BREAKING** (`ratv-mrp` only): `encode`, `try_encode` and `encode_type` take the new
  `Header` in place of `identifier: Option<&str>`. The maintainer accepted this break.
- New in `ratv-mrp`: `Header`, `UuidText`, `Envelope::identifier_uuid`, `ActivePlayer`,
  `NowPlayingState::active_player` and `active_player_version`, `PlayerPathBytes`,
  `MAX_PLAYER_PATH_LEN`, `PathPayload`, `try_encode_with_path`, `messages::disconnected` and
  `messages::resolve_command`.

Not a breaking change of the public API of `ratv`. A caller of `mrp::Client::messages` sees
UUID identifiers, and may get fewer messages, because the library does not ask for artwork and
keyboard updates.

Messages that only ratv sends stay as they are: MRP voice input (`REGISTER_VOICE_INPUT_DEVICE`,
`SEND_VOICE_INPUT`), `GET_KEYBOARD_SESSION`, `GET_VOLUME_MUTED`, `TEXT_INPUT` and the volume
queries at connect.

Not in this change (design.md, "Non-Goals", has the reason for each):

- Fields of iOS with a value that the code read does not show: `senderID` of a command, the
  `details` of the volume messages, the `label` of a queue request, the visibility field of
  the client in a player path, the pairing flags, the group and cluster fields, the archive
  form of a language option. On iOS the calling app
  builds the first three, and that app was not read.
- Messages of iOS for features that ratv does not have: `DEVICE_INFO_UPDATE`,
  `UPDATE_ACTIVE_SYSTEM_ENDPOINT`, `GENERIC`, `ADJUST_VOLUME`, `SET_DISCOVERY_MODE`, hosted
  endpoints, group sessions, microphone connections, listening mode, conversation detection.
- A check of the last supported message type of the device before a send.

Protocol messages: MRP `DEVICE_INFO`, `SET_CONNECTION_STATE`, `CLIENT_UPDATES_CONFIG`,
`SEND_COMMAND`, `PLAYBACK_QUEUE_REQUEST`, `SET_VOLUME`, `SET_VOLUME_MUTED`, and the header of
every MRP message. Source: a code read of iOS 27.3.1 (iPhone17,3, build 24C101: `mediaremoted`
and the frameworks MediaRemote, MediaPlaybackCore and MediaPlayer). The code of tvOS was not
read for this change. The change must be checked with a real Apple TV on tvOS 27.3 or later
before the merge (design.md, "Device check").

No new dependencies. No change to the `.proto` files: every field that this change sends is
already in them.

## Capabilities

### New Capabilities

### Modified Capabilities

- `mrp-connection`: the values of the device info; the flags of the updates request; the unique
  identifier of each message; UUID request identifiers; the `Disconnected` state at close; the
  `Header` of the `ratv-mrp` encoders.
- `playback-control`: the options that each MRP command carries; the player path of a command;
  the `ratv-mrp` builders for both.
- `mrp-now-playing`: the fields of each playback queue request; the client and player messages
  that the state keeps; `active_player`.
- `volume-and-outputs`: the identifier of the MRP volume and mute messages.

## Impact

- Code: `crates/ratv-mrp/src/envelope.rs` (`Header`, `UuidText`, the encoders),
  `crates/ratv-mrp/src/messages.rs` (device info, updates flags, queue requests, new builders),
  `crates/ratv-mrp/src/player.rs` (kept client and player messages, `active_player`),
  `crates/ratv-mrp/src/lib.rs` (exports),
  `crates/ratv/src/mrp.rs` (identifiers, pending requests, command options, player path, volume
  identifiers, close), `crates/ratv/src/rng.rs` (UUID bytes without an allocation, the origin
  identifier).
- Tests: unit tests in the files above, `crates/ratv-mrp/tests/allocations.rs`,
  `crates/ratv-mrp/benches/mrp.rs`, `crates/ratv/tests/mrp.rs`, `crates/ratv/tests/both.rs`,
  `crates/ratv/tests/support/mrp_device.rs`, `fuzz/fuzz_targets/mrp.rs`,
  `fuzz/fuzz_targets/archive.rs`.
- Docs: rustdoc, `README.md` and `crates/ratv/README.md` ("Tested", notes about MRP),
  `crates/ratv-mrp/README.md`, `docs/ARCHITECTURE.md` (identifiers, connect and close),
  `CHANGELOG.md`.
- New ADR 0046.
