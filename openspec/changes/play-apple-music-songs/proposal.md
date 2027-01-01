# Proposal

## Why

A host cannot start given songs on the Apple TV with the calls of the library. The device takes
a list of Apple Music catalog songs in one MRP command, but a host must build that command
itself: a `SendCommandMessage` with a binary plist that holds a protobuf message with no
`.proto` type. The maintainer decided on 2027-01-01 that clients of the library must not build
MRP messages themselves, and that this feature moves into ratv. The command needs no media
browsing in ratv and no developer license: the song ids come from public
`music.apple.com` links and from the public iTunes lookup.

ADR 0018 excludes "Playing a given movie, show or song". A new ADR 0052 supersedes the song
part.

## What Changes

- New call `play_apple_music_songs(&AppleMusicSongs)` on `ratv::mrp::Client` and on
  `ratv::AppleTv`, and the new type `AppleMusicSongs` with the song ids, an optional album id
  and a start index. The call replaces the queue of the Music app with the given Apple Music
  catalog songs and starts playback at the song with the index `start`.
- Three new builders in `ratv-mrp`: the two queue commands, and `for_music`, which makes a
  command name the Music app.
- New values `Argument::Songs` and `Argument::StartIndex`.
- `crates/ratv/README.md` "Not supported" names only movies and shows. The feature list and the
  notes files get the new call and what the device did.
- The example `remote` gets a command for the new call, for the device test.

Not in this change: playlists, radio stations, songs that are only in the library of the user,
movies and shows, media browsing, and a way to bring the Music app to the front.

Not a breaking change: the calls, the type and the builders are new, and `Argument` is
`#[non_exhaustive]`.

Protocol messages, all MRP: `SendCommandMessage` with the commands `PrepareForSetQueue` (58),
`SetPlaybackQueue` (48) with `CommandOptions.systemAppPlaybackQueueData`,
`PlayItemInPlaybackQueue` (57) and `Play`, and the answer `SendCommandResultMessage`. The form
of the two queue commands comes from the public pull request 227 of
`unfoldedcircle/integration-appletv` (a capture of iOS 27 that sends to tvOS 27).

Checked on an Apple TV 4K (AppleTV18,1) with tvOS 27.3.1 on 2027-01-01, with the example
`music_queue_probe` and the example `remote`: a list of 12 songs with an album id, one song
without an album id, only the songs 6 to 12 of the album, a song id that is not valid, a queue
that is set without a start of playback, and a move to a later song followed by `play` of
`remote`. Must be checked before the work is done: the call
itself, with each step sent right after the answer of the step before (`design.md`, Open
Questions).

No new dependency. `ratv-mrp` already depends on `ratv-codec`, which has the plist encoder.

## Capabilities

### New Capabilities

### Modified Capabilities

- `playback-control`: the new call, its steps, its checks and the builders of the protocol
  crate. Two requirements about the options and the player path of MRP commands name the new
  call as an exception.
- `apple-tv-handle`: the new call uses MRP only.
- `error-model`: `Argument` gets `Songs` and `StartIndex`.

## Impact

- Code: `crates/ratv-mrp/src/messages.rs` and a new module for the queue data in
  `crates/ratv-mrp/src`, `crates/ratv/src/mrp.rs`, `crates/ratv/src/apple_tv.rs`,
  `crates/ratv/src/error.rs`.
- Tests: unit tests in `ratv-mrp` and in `crates/ratv/src/error.rs`, the fake device in
  `crates/ratv/tests/support/mrp_device.rs`, tests in `crates/ratv/tests/mrp.rs` and
  `crates/ratv/tests/both.rs`.
- Fuzz: none. The queue data is only encoded; no parser changes.
- Allocation tests: none. The call is not on a hot path.
- Examples: `crates/ratv/examples/remote.rs`.
- Docs: rustdoc, `crates/ratv/README.md`, `docs/device-notes.md`, `docs/protocol-notes.md`,
  `docs/ARCHITECTURE.md` if its call table names the queue calls, `CHANGELOG.md`,
  `docs/adr/0052-playing-given-apple-music-songs-is-in-scope.md` and the ADR index.
