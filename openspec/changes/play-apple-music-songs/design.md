# Design

## Context

See `proposal.md` for the reason. Current State Analysis at commit `e20eedd`:

- No call of the library sets a queue. `mrp::Client` has one call that picks an item of the
  queue of the device: `play_queue_item(index)` (`crates/ratv/src/mrp.rs:1680`), which sends
  `PlayItemInPlaybackQueue` with the queue offset `index + 1`
  (`messages::play_queue_offset`, `crates/ratv-mrp/src/messages.rs:280`).
  `AppleTv::play_queue_item` (`crates/ratv/src/apple_tv.rs:1765`) ends the chain of skips while
  paused and calls it.
- The generated code has what the feature needs: `Command::SetPlaybackQueue` = 48,
  `Command::PlayItemInPlaybackQueue` = 57 and `Command::PrepareForSetQueue` = 58
  (`crates/ratv-mrp/src/generated.rs:5091`, `:5098`, `:5099`), and
  `CommandOptions::system_app_playback_queue_data` (`generated.rs:4645`). No `.proto` type
  exists for the track list inside the queue data.
- `run_command` (`mrp.rs:1531`) sets `commandID` and `sendOptions` 0 where they are not set
  (`messages::resolve_command`, `messages.rs:107`), waits for the answer and turns a
  `sendError` or a `handlerReturnStatus` that is not 0 into `Error::CommandFailed`
  (`crates/ratv/src/error.rs:95`). It sends with `request_with_path` (`mrp.rs:1234`), which
  appends the path of the active player. `try_encode_with_path`
  (`crates/ratv-mrp/src/envelope.rs:390`) appends nothing when the message has its own player
  path. So a command with its own `sendOptions` and its own player path goes through
  `run_command` as built.
- `mrp::Client::request` (`mrp.rs:1227`) sends a message as given and does not map the command
  result to an error.
- `ratv-mrp` depends on `ratv-codec` (`crates/ratv-mrp/Cargo.toml`), which has the plist
  encoder `Value::encode` (`crates/ratv-codec/src/bplist.rs:195`).
- A message is at most 4 MiB after encoding (`crates/ratv-airplay/src/datastream.rs:30`); a
  larger one fails with `InvalidArgument(Argument::MessageSize)` and is not queued
  (`mrp.rs:1194`).
- `Argument` has 15 values (`error.rs:4`) and is `#[non_exhaustive]`.
- The fake device answers each `SendCommandMessage` in `command_reply`
  (`crates/ratv/tests/support/mrp_device.rs:908`) and keeps the messages in its log.
- `crates/ratv/examples/music_queue_probe.rs` builds the two queue commands by hand and sends
  them with `request`. The example `remote` has `play_item=<n>` and `play`.
- `crates/ratv/README.md:698` lists "Play a given movie, show or song" under "Not supported".

The wire format, from the public pull request 227 of `unfoldedcircle/integration-appletv` (a
capture of iOS 27 that sends to tvOS 27). The meaning of a field is not known unless a device
test below shows it.

- Two `SendCommandMessage` requests, each with `sendOptions` 1, a new upper-case UUID as
  `commandID`, and a player path that holds only a client with the bundle identifier
  `com.apple.TVMusic`:
  1. `PrepareForSetQueue`, with no other option.
  2. `SetPlaybackQueue` with `systemAppPlaybackQueueData`, a binary plist:
     `{PQty: 7, PQci: "com.apple.music.playbackqueue.tracklist", PQcd: <track list>,
     PQfn: "library", PQri: 0, PQip: <bool>}`.
- The track list is a protobuf message:
  - field 2, the section: `1: 1`; optional `2: {1: 1, 2: <album id>}`; one field 3 for each
    song: `{1: 1, 2: {1: 1, 3: <song id>, 4: <song id>, 5: 0, 6: 0}, 3: 0}`; `4: "library"`;
  - then `4: 0`, `5: 1`, `6: 1` and `7`, a double with the value 4.0.
  - Field 1 of the capture holds the account, the device id and a token of the iPhone. It is
    not sent.

Device facts, Apple TV 4K (AppleTV18,1), tvOS 27.3.1, 2027-01-01. All songs were from one
album:

- 12 songs with the album id: song 1 played. Both answers had `sendError` 0 and
  `handlerReturnStatus` 0. `SetPlaybackQueue` was answered in 0.2 s to 1.2 s.
- One song without an album id: it played.
- Another app was playing: it was paused. The Music app did not come to the front (seen by the
  maintainer).
- The track list field 4 with the value 3, field 5 with 4 and field 6 with 4, one at a time:
  song 1 still started. None is a start index.
- Only the songs 6 to 12, with the album id: playback started at song 6.
- A song id that is not valid (1): `sendError` 0 and `handlerReturnStatus` 2. The Music app
  stopped and its old queue was gone.
- `PQip` false: the queue was set and the Music app was paused on song 1, status 0.
- After that, `PlayItemInPlaybackQueue` with the queue offset 5 (`play_item=4` of `remote`,
  which sends the offset `index + 1`): the current item moved from song 1 to song 6, still
  paused. Then `play` of `remote` (`AppleTv::play`; the command that it sent was not logged):
  song 6 played. Each was its own run of `remote`.
- The Music app was closed in the app switcher first (done by the maintainer, not checked by
  the probe), `PQip` true: the two commands took 0.3 s and 0.8 s, and song 1 played.
- After the command the device pushes a state for `com.apple.TVMusic` with about 10 queue
  items. Their identifiers are made by the device; they are not the song ids.

Not checked: the steps of a start index sent right after each other on one connection; a start
song beyond the pushed queue items; `PQip` false while another app plays; a list longer than
12 songs; the device right after a restart; an account without Apple Music;
`CommandOptions.systemAppPlaybackQueue` (field 78); `PlayItemInPlaybackQueue` and `Play` with a
player path that names only the Music app; which command `play` of `remote` sent; several
songs without an album id; songs of more than one album; a start index while the Music app is
closed; whether the device lists commands for the Music app while it is closed.

## Goals / Non-Goals

**Goals:**

- One call plays a list of Apple Music catalog songs in the Music app, from a chosen song.
- The full list is in the queue also with a start index, so "previous" reaches the songs
  before the start song.
- A host needs no MRP type for the call.

**Non-Goals:**

- Playlists, radio stations and songs that are only in the library of the user: no capture
  exists for them.
- Movies and shows (ADR 0018 stays in force for them).
- Media browsing and a search for ids.
- Bringing the Music app to the front. A host launches `com.apple.TVMusic` over Companion
  itself.
- A map from a queue item of the device to a song id. The identifiers of the device are not
  the song ids.
- Shuffle, repeat or a start position in the call. `set_shuffle`, `set_repeat` and `seek`
  exist.

## Decisions

- **One call, `play_apple_music_songs(&AppleMusicSongs)`,** on `mrp::Client` and on
  `AppleTv`. `AppleMusicSongs` is a `#[non_exhaustive]` struct with public fields, as
  `ClientOptions` is. It has `new(songs)` and no `Default`, because the song list has no
  default. Decided by the maintainer on 2027-01-01: the type can get new fields without a
  break. The type and `MAX_QUEUE_SONGS` are in `ratv::mrp` only, as `ShuffleMode` and the
  other MRP types that `AppleTv` takes. The ids are `u64`: the track list
  holds them as protobuf integers, and the ids of the device tests were numbers.
  Alternative: three plain arguments (`&[u64]`, `Option<u64>`, `usize`). Rejected by the
  maintainer: a new value later needs a new call or a break.
  Alternative: ids as `&str`. Rejected: the library would parse them, and text that is not a
  catalog id would look valid.
- **The start index is sent as three steps** when `start` is above 0: `SetPlaybackQueue` with
  the full list and `PQip` false, then `PlayItemInPlaybackQueue` with the queue offset `start`,
  then `Play`. Decided by the maintainer on 2027-01-01, over "send only the songs from the
  start song on": the full list is then in the queue, and "previous" reaches the earlier songs.
  With `start` 0 the call sends `PQip` true and no more steps, as the capture does.
- **The queue offset is `start`.** After `SetPlaybackQueue` with `PQip` false the current item
  is song 1, and the offset counts from the current item: offset 5 moved to song 6 on the
  device. The offset is used, not the item identifier, because Music rejects the content item
  id (`messages::play_queue_offset`). So the call does not wait for the queue push of the
  device and does not need its item identifiers.
- **Each step names the Music app.** All commands of the call carry a player path with only
  the client `com.apple.TVMusic`, as the capture does for the two queue commands. The path of
  the active player is not used: another app can be the active one, and `Play` would then go
  to that app.
- **`sendOptions`:** 1 for `PrepareForSetQueue` and `SetPlaybackQueue` (the capture), 0 for
  `PlayItemInPlaybackQueue` and `Play` (what the library sends today for each command;
  ADR 0046: ratv does not guess a value of iOS).
- **Each step waits for its answer,** as every MRP playback command does. A step that fails
  ends the call with its error; the steps after it are not sent. The library does not undo a
  queue that was set. The rustdoc states the state of the device after each failure:
  - `PrepareForSetQueue` fails: nothing else was sent; what the device did is not known.
  - `SetPlaybackQueue` fails with `Error::CommandFailed` (`handler_status` 2 for a song id that
    is not valid on the device): the Music app has stopped and its old queue is gone.
  - `PlayItemInPlaybackQueue` fails: the new queue is set and the Music app is paused on the
    first song.
  - `Play` fails: the Music app is paused on the start song.
  - After `Error::NoAnswer` the step may still have run.
  Alternative: an own error type that names the step. Rejected: the caller acts in the same
  way for each step (show the error, or call again), and `Error::CommandFailed` already holds
  the values of the device.
- **Checks before anything is sent:** an empty list and a list over the limit fail with
  `InvalidArgument(Argument::Songs)`; a `start` that is not below the number of songs fails
  with `InvalidArgument(Argument::StartIndex)`. The song list is checked first. The ids are
  not checked: the device decides which id is valid.
- **The builders are in `ratv-mrp`:** the public functions `messages::prepare_for_set_queue`,
  `messages::set_music_queue` and `messages::for_music`, and a private module `music_queue`
  that encodes the track list and the plist. They check nothing, as the other command builders
  ("MRP command messages do not check values"). The track list is written with the protobuf
  encoding functions of `prost`; no `.proto` file is added, because the message has no known
  type name.
- **`AppleTv::play_apple_music_songs` ends the chain of skips while paused,** as
  `play_queue_item` does: the item changes.
- **The call does not check the command list of the app** (ADR 0020 has this check for the
  playback calls of `AppleTv`). The list is the list of the active app, which can be another
  app, and the Music app may not run. The two queue commands worked on the device with the
  Music app closed. `play_queue_item` has no such check either.
- **No new log line.** The call itself logs nothing, so it never logs a song id. Its messages
  are logged as every MRP message is (`logging-and-privacy`).
- **ADR 0052** supersedes the song part of ADR 0018.

Public API, additive:

```rust
// ratv::mrp::Client and ratv::AppleTv
impl Client {
    /// Replaces the queue of the Music app with these Apple Music catalog
    /// songs and plays the song `songs.songs[songs.start]`.
    pub async fn play_apple_music_songs(&self, songs: &AppleMusicSongs<'_>) -> Result<(), Error>;
}

/// Apple Music catalog songs for `play_apple_music_songs`.
/// In `ratv::mrp`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AppleMusicSongs<'a> {
    /// The song ids, in play order.
    pub songs: &'a [u64],
    /// The album id, if all songs are from one album.
    pub album: Option<u64>,
    /// The index in `songs` of the song to start with.
    pub start: usize,
}

impl<'a> AppleMusicSongs<'a> {
    /// The songs with no album id, from the first song.
    pub const fn new(songs: &'a [u64]) -> Self;
}

/// The largest number of songs of `play_apple_music_songs`.
pub const MAX_QUEUE_SONGS: usize = 500; // ratv::mrp

#[non_exhaustive]
pub enum Argument {
    // ...
    /// A song list that is empty or has too many songs.
    Songs,
    /// A start index that is not in the song list.
    StartIndex,
}

// ratv_mrp::messages
pub fn prepare_for_set_queue() -> SendCommandMessage;
pub fn set_music_queue(songs: &[u64], album: Option<u64>, play: bool) -> SendCommandMessage;
pub fn for_music(msg: SendCommandMessage) -> SendCommandMessage; // sets the Music player path

// A host: play an album from its third song.
let mut songs = AppleMusicSongs::new(&song_ids);
songs.album = Some(album_id);
songs.start = 2;
tv.play_apple_music_songs(&songs).await?;
```

The usage lines show the shape only.

Bounds:

- At most `MAX_QUEUE_SONGS` (500) songs. A longer list fails with
  `InvalidArgument(Argument::Songs)` and nothing is sent. A song takes at most 36 bytes in the
  track list, so 500 songs are below 20 KiB, far below the 4 MiB message limit. The number is
  a choice, not a limit of the device; the device test sends a list of this size (Open
  Questions).
- Each step uses the request time limit of the client (`ClientOptions::timeout`). The call
  sends at most 4 requests, so it ends within 4 time limits.
- No new queue and no new buffer that lives longer than the call.

## Risks / Trade-offs

Failure Mode Analysis (public API and a wire encoder):

- [A song id that the device does not know] → `Error::CommandFailed` with `handler_status` 2.
  The old queue of the Music app is gone. The rustdoc says so; the library cannot check an id
  first.
- [A step after `SetPlaybackQueue` fails or gets no answer] → The call fails with the error of
  that step. The queue is set. The Music app is paused on the first song, or on the start
  song when only `Play` failed. The rustdoc says so. `Error::is_not_sent` is true only for the
  failing message, as for every call (`error-model`, "is_not_sent covers only the failing
  message").
- [The future is dropped between two steps] → The same state as a failed step. No task keeps
  running.
- [Another app plays] → The queue command pauses it (seen with `PQip` true). With a start
  index, `Play` names the Music app, so it cannot start the other app. Not checked with `PQip`
  false (Open Questions).
- [The start song is beyond the items that the device pushed] → The offset is sent without a
  look at the pushed items. Not checked on the device (Open Questions). If it fails there, the
  artifacts change before the call ships (ADR 0019).
- [The device is slower than the time limit, for example right after a restart] →
  `Error::NoAnswer`; the command may still run. The caller reads `now_playing`.
- [Apple changes the queue data in a later tvOS version] → The device answers with an error,
  or plays nothing. The device notes name the tested version.
- [An account without Apple Music] → Not checked. The rustdoc says that the call needs an
  Apple Music subscription on the device, as far as known.
- [A caller passes an album id that does not match the songs] → Not checked on the device.
  The rustdoc says that the album id is the album of all songs, and `None` when they come
  from more than one album.
- [Public API] → Two additive methods, one additive type, one additive constant, two additive
  `Argument` values and three additive builder functions.
- [Encoder bug] → Unit tests compare the track list and the plist with bytes built from the
  capture form; the fake device decodes the plist and checks the ids.

## Migration Plan

Verification:

- Unit tests in `ratv-mrp`: the track list bytes with and without an album id, for one song
  and for several; the plist keys and values with `PQip` true and false; the two command
  messages (command, `sendOptions` 1, the Music player path, no other option).
- Unit tests in `crates/ratv/src/error.rs`: the texts of the two new `Argument` values.
- Tests against the fake MRP device, which gets a way to answer a given command with a send
  error or a chosen handler status: `crates/ratv/tests/mrp.rs` for each scenario of the
  `playback-control` delta, `crates/ratv/tests/both.rs` for the `AppleTv`
  call and the handle without MRP.
- No fuzz target: no parser changes. No allocation test: not a hot path.
- Feature sets: the default set and the CI feature loop. The call needs the feature `mrp`.
- Test with a real Apple TV, each run approved by the maintainer, with the new command of the
  example `remote`. The runs answer the Open Questions. Each shipped behavior is tested before
  the work is done (ADR 0019).

Rollback: the call, the constant, the builders and the `Argument` values are additive. A
caller that does not use them gets the behavior of today.

## Open Questions

Answered by the device test. They do not block the start of the work, but a "no" changes the
artifacts before the call ships:

1. Do the three steps of a start index work when each is sent right after the answer of the
   step before, on one connection?
2. Does a start song beyond the about 10 pushed queue items work (for example song 12 of 12)?
3. With `PQip` false while another app plays: is that app paused, and does `Play` start the
   Music app?
4. Do `PlayItemInPlaybackQueue` and `Play` work with a player path that names only the Music
   app and `sendOptions` 0?
5. Does a list of 500 songs work?
6. Do several songs without an album id work, also songs of more than one album?
7. Does a start index work while the Music app is closed?

Answered by the maintainer on 2027-01-01: the call takes an options struct, and the limit is
500 songs.
