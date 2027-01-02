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
  the probe; in the later test rounds the app was not in the app switcher), `PQip` true: the
  two commands took 0.3 s and 0.8 s, and song 1 played.
- After the command the device pushes a state for `com.apple.TVMusic` with about 10 queue
  items. Their identifiers are made by the device; they are not the song ids.

Device facts for the start index, same device, 2027-01-01 and 2027-01-02, from six test
rounds with the options `start`, `wait`, `hop`, `retry`, `pause` and `again` of
`music_queue_probe`. A run below is one call of the probe. The probe sent `SetPlaybackQueue`
with `PQip` false, then `PlayItemInPlaybackQueue` and `Play` with `sendOptions` 0 and a player
path with only the Music client, all on one connection. The song that played was named by the
maintainer in the first two rounds and read from the now playing value in the last four. The
Music app was never open on the screen and was not in the app switcher; it ran in the
background with the same process id in all runs:

- 12 songs with the album id, the move right after the answer of `SetPlaybackQueue`: song 6
  played, and song 12 played. `previous`, sent two times, then reached the song before.
- 3 songs without an album id, and 6 songs of two albums without an album id: the right song
  played.
- 500 songs without an album id, `start` 0: song 1 played.
- One move in the list of 500 songs: the offsets 20, 30, 50, 75 and 90 worked. The offsets
  100, 250 and 499 were refused, 499 also after a wait of 3 s and 100 after 1.5 s. So the
  largest move that works is between 90 and 99 songs.
- Moves with 0.3 s before each: moves of 20 reached song 101 and song 500, moves of 50 and of
  75 reached song 500. Moves of 20 with no time between them: the third move was refused,
  and one of the two moves before it had no effect (song 21 played).
- A refused move has `sendError` 0 and `handlerReturnStatus` 0. Only the nested
  `commandResult.sendError` has a value: `InvalidOptions` (7), with the text
  `InvalidCommandOptions`. The `Play` that followed then played song 1.
- A move right after `SetPlaybackQueue` was sometimes refused in the same way, also for a
  small offset: once while another app played, and in 6 of 22 runs with 12 songs while
  the Music app was paused. A first move of 50 in the list of 500 songs was never refused (15
  runs, paused). A first move below the size limit was never refused when the Music app
  played before the call.
- With one move, or with 0.2 s before each later move, a refused move that was sent again
  every 0.2 s worked at the second resend: in 6 runs the same move was refused two times in a
  row, and each run ended on the right song. In 4 of them it was the first move, while the
  Music app was paused.
- With 0.2 s or 0.3 s before each later move, all refused moves came in the first second
  after `SetPlaybackQueue`. With no time between the moves, moves were refused during the
  whole call.
- A wait of 0.2 s or more before the first move, while the Music app was paused or another
  app played: it was not refused (9 runs).
- Moves of 50 with no time between them, a refused move sent again after 0.2 s, `start` 499
  and 260: each move that was not refused had an answer with no error, but 8 of 8 runs ended
  before the start song. Between 1 and 4 moves had no effect.
- Moves of 50 with 0.3 s before each move after the first, also before a resend, `start` 499
  (6 runs, the Music app paused), 260 (4 runs, the Music app played) and 60 (4 runs, paused):
  14 of 14 runs ended on the start song. In 13 of them the second move was refused once, and
  it worked when it was sent again after 0.3 s.
- Another app played a video, `start` 2: the video was paused and the Music app played in the
  background; the other app stayed on the screen. Song 3 played in 2 of 3 runs (one of them
  with a wait of 2 s before the move); in the third the move was refused (see above).

Not checked: the device right after a restart, and the Music app when its process does not
run; an account without Apple Music; `CommandOptions.systemAppPlaybackQueue` (field 78); which
command `play` of `remote` sent; a refused first move that is sent again after 0.3 s; a move
that is sent again while another app plays; whether a move can have no effect also with 0.3 s
between the moves (14 runs had none); the exact limit of one move; whether the limit depends
on the list; whether the device lists commands for the Music app while it is not the active app.

Device test of the call, the same Apple TV 4K (AppleTV18,1, build 24K330), 2027-01-02. Each
call was sent with the command `music=` of the example `remote`, on a new connection. The test
compared the title that the device reported 3 s after the call with the title of the start
song, and the maintainer listened.

- The album of 12 songs with its album id: `start` 0, 5 and 11 played the start song. After
  `start` 5, `previous` sent two times reached song 4: each `previous` moved one song back.
- Another app played a video, `start` 5 of 12: the start song played, the video was paused.
- The Music app paused, `start` 5 of 12: 10 of 10 runs played the start song. The calls took
  0.3 s.
- 100 songs without an album id, `start` 60, another app played a video before each run: 5 of
  5 runs played the start song. The calls took 1.5 s to 1.9 s.
- 500 songs without an album id: `start` 0 (1.7 s), `start` 100 (1.1 s) and `start` 499 (5 of
  5 runs, 3.8 s to 4.1 s) played the start song.
- 5 songs of several albums without an album id: `start` 0 and 3 played the start song.
- One song id that is not valid (1): the call failed with `Error::CommandFailed` with
  `handler_status` 2.
- A song id that is valid followed by one that is not (1): the call returned `Ok` and the
  valid song played. Not checked: what the device did with the second entry.

No call played a wrong song. Not checked: how many moves were refused and sent again; the log
level of the test did not show it.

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
  other MRP types that `AppleTv` takes. The ids are `u64`: the track list holds them as
  protobuf integers, and the ids of the device tests were numbers.
  Alternative: three plain arguments (`&[u64]`, `Option<u64>`, `usize`). Rejected by the
  maintainer: a new value later needs a new call or a break.
  Alternative: ids as `&str`. Rejected: the library would parse them, and text that is not a
  catalog id would look valid.
- **The start index is sent as steps** when `start` is above 0: `SetPlaybackQueue` with
  the full list and `PQip` false, then one or more `PlayItemInPlaybackQueue` moves to the start
  song, then `Play`. Decided by the maintainer on 2027-01-01, over "send only the songs from the
  start song on": the full list is then in the queue, and "previous" reaches the earlier songs.
  With `start` 0 the call sends `PQip` true and no more steps, as the capture does.
- **The moves add up to `start`, and one move is at most 50 songs.** After `SetPlaybackQueue`
  with `PQip` false the current item is song 1, and the offset counts from the current item:
  offset 5 moved to song 6 on the device. The device refused one move of 100 songs and took
  one of 90, so the call moves in steps of at most 50 (`start` 499 is 9 moves of 50 and one of
  49). The offset is used, not the item identifier, because Music rejects the content item id
  (`messages::play_queue_offset`). So the call does not wait for the queue push of the device
  and does not need its item identifiers.
  Alternative: a limit of 90 for `start`. Rejected: a host could not start a long playlist at
  a later song.
  Alternative: send only the songs from the start song on. Rejected by the maintainer (see
  above).
- **The call waits 300 ms before each move after the first.** Decided by the maintainer on
  2027-01-02. The device took moves that came right after each other without an error, but
  some of them had no effect, so the wrong song played. With 0.3 s between the moves each run
  ended on the start song. The first move is sent right after the answer of
  `SetPlaybackQueue`, so a call with `start` up to 50 has no wait when no move is refused. `start`
  499 waits 2.7 s, and 3.0 s with the one refused move that the device usually had.
  Alternative: no wait. Rejected: the wrong song plays and the call returns `Ok`.
  Alternative: a limit of 50 for `start`, one move. Rejected by the maintainer.
- **A refused move is sent again.** When the answer to a move has send error 0, handler
  status 0 and the nested send error `InvalidOptions`, the call sends the same move again after the same wait of 300 ms, at most
  10 times in one call. The device refused some moves in the first second after
  `SetPlaybackQueue` and took them 0.3 s later.
- **The commands of this call read the nested send error.** An answer with a nested
  `commandResult.sendError` that is not 0 fails with `Error::CommandFailed`, with that value
  in `send_error` when the answer has no send error of its own. Decided by the maintainer on
  2027-01-02: only the commands of this call do
  so. The other playback calls keep their rule (`playback-control`, "MRP command results
  become errors"): their nested value was not tested on a device.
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
  - A `PlayItemInPlaybackQueue` move fails, also after the last try: the new queue is set and
    the Music app is paused on the first song, or on a song before the start song when an
    earlier move worked.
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
  app. The call worked on the device while the Music app ran in the background and another
  app was the active one. `play_queue_item` has no such check either.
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
  a choice, not a limit of the device; a list of this size worked on the device.
- One move is at most 50 songs, so a call sends at most 10 moves.
- The call waits 300 ms before each move after the first, also before a move that is sent
  again.
- A refused move is sent again at most 10 times in one call. After that the call fails with
  `Error::CommandFailed` with `send_error` 7.
- Each request uses the request time limit of the client (`ClientOptions::timeout`). The call
  sends at most 23 requests (2 queue commands, 10 moves, 10 more tries, `Play`) and waits at
  most 5.7 s between them (19 waits of 300 ms).
- No new queue and no new buffer that lives longer than the call.

## Risks / Trade-offs

Failure Mode Analysis (public API and a wire encoder):

- [A song id that the device does not know] → `Error::CommandFailed` with `handler_status` 2.
  The old queue of the Music app is gone. The rustdoc says so; the library cannot check an id
  first.
- [A move is refused because it came too soon] → It is sent again after 300 ms, at most 10
  times in one call. This worked in each of the 13 device runs with this timing that had a
  refused move.
- [The device reports a refused command only in the nested result] → The commands of this
  call read the nested send error. Without this the call would return `Ok` and the first song
  would play.
- [A step after `SetPlaybackQueue` fails or gets no answer] → The call fails with the error of
  that step. The queue is set. The Music app is paused on the first song, on a song before
  the start song, or on the start song when only `Play` failed. The rustdoc says so.
  `Error::is_not_sent` is true only for the failing message, as for every call (`error-model`,
  "is_not_sent covers only the failing message").
- [The future is dropped between two steps] → The same state as a failed step. No task keeps
  running.
- [Another app plays] → The queue command pauses it, also with `PQip` false. `Play` names the
  Music app, so it cannot start the other app. The Music app then plays in the background.
- [The start song is far from the first song] → Moves of at most 50 songs, 300 ms apart.
  Without the wait the device dropped moves with no error. Song 500 of 500 played on the
  device with moves of 50 and of 75.
- [The limit of one move is lower for another list or tvOS version] → The move is refused at
  each try and the call fails with `Error::CommandFailed`; `Play` is not sent. The device
  notes name the tested version.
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
  error, a chosen handler status or a nested send error, for a chosen number of answers:
  `crates/ratv/tests/mrp.rs` for each scenario of the `playback-control` delta,
  `crates/ratv/tests/both.rs` for the `AppleTv` call and the handle without MRP. These tests
  run in real time: the fake device uses real sockets, and a paused clock jumps to the next
  timer at each wait for a socket. They check that a later move comes at least 300 ms after
  the move before it.
- Unit tests of the move plan in `crates/ratv/src/mrp.rs` (no clock and no socket): the exact
  wait before each move, a refused move, the limit of 10 more tries and the shared limit.
  Unit tests there also cover the scenarios "An answer with its own send error and a nested
  one" and "The nested send error 7 with a handler status", which have no test with the fake
  device.
- No fuzz target: no parser changes. No allocation test: not a hot path.
- Feature sets: the default set and the CI feature loop. The call needs the feature `mrp`.
- Test with a real Apple TV, each run approved by the maintainer, with the new command of the
  example `remote`: the call itself repeats the cases that the probe ran (Open Questions).
  Each shipped behavior is tested before the work is done (ADR 0019).

Rollback: the call, the constant, the builders and the `Argument` values are additive. A
caller that does not use them gets the behavior of today.

## Open Questions

None is open. The device runs of 2027-01-01 and 2027-01-02 (Context, "Device facts for the
start index") gave these answers. They were run with the probe, not with the call. The device
test of the call repeated the cases on 2027-01-02 (Context, "Device test of the call"):

1. Do the steps of a start index work when each is sent right after the answer of the step
   before, on one connection? Yes while the Music app plays. While it is paused, or another
   app plays, the first move is sometimes refused. A refused first move worked at the second
   resend, 0.2 s apart (4 runs, the Music app paused). A refused second move worked when it
   was sent again after 0.3 s (13 runs). Not checked: a refused first move sent again after
   0.3 s, and a resend while another app plays. Later moves need 0.3 s between them: without
   it some moves have no effect.
2. Does a start song beyond the about 10 pushed queue items work? Yes, up to a move of 90
   songs. A move of 100 songs is refused. Moves of at most 50 and 75 songs reached song 500.
3. With `PQip` false while another app plays: is that app paused, and does `Play` start the
   Music app? Yes. The Music app plays in the background; the other app stays on the screen.
4. Do `PlayItemInPlaybackQueue` and `Play` work with a player path that names only the Music
   app and `sendOptions` 0? Yes.
5. Does a list of 500 songs work? Yes, from song 1 and from song 500.
6. Do several songs without an album id work, also songs of more than one album? Yes.
7. Does a start index work while the Music app is closed? Not checked: the Music app ran in
   the background in all runs and was not in the app switcher, so it could not be closed.

Answered by the maintainer on 2027-01-01: the call takes an options struct, and the limit is
500 songs. On 2027-01-02: only the commands of this call read the nested send error.
