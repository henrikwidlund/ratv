# Tasks

## 1. Builders in `ratv-mrp`

- [ ] 1.1 A private module `music_queue` in `crates/ratv-mrp/src` that encodes the track list (section, optional album, one entry for each song, the fixed fields 4, 5, 6 and 7) and the queue plist (`PQty`, `PQci`, `PQcd`, `PQfn`, `PQri`, `PQip`) with `ratv_codec::bplist`; unit tests compare the bytes for one song, for several songs, with and without an album id, and the plist with `PQip` true and false
- [ ] 1.2 `messages::prepare_for_set_queue`, `messages::set_music_queue` and `messages::for_music` in `crates/ratv-mrp/src/messages.rs`, with rustdoc (the source of the form, what is not known, no checks); unit tests for each scenario of "The protocol crate builds the Music queue commands"
- [ ] 1.3 `crates/ratv-mrp/README.md` if it lists the message builders

## 2. The call in `ratv`, needs phase 1

- [ ] 2.1 `Argument::Songs` and `Argument::StartIndex` in `crates/ratv/src/error.rs` with rustdoc and the texts `songs` and `start index`; the unit test of the argument texts covers them; the rustdoc of `Error::InvalidArgument` names the two cases
- [ ] 2.2 `mrp::MAX_QUEUE_SONGS`, `mrp::AppleMusicSongs` (`#[non_exhaustive]`, `new`, public fields, rustdoc; in `ratv::mrp` only) and `mrp::Client::play_apple_music_songs` in `crates/ratv/src/mrp.rs`: the checks, the steps through `run_command`, whose doc comment says that set options and an own player path are kept; no log line of its own; rustdoc: where the ids come from, the album id rule, the steps, the errors and the state of the device after each failure (a bad id clears the old queue), that the Music app does not come to the front, what is not known
- [ ] 2.3 `AppleTv::play_apple_music_songs` in `crates/ratv/src/apple_tv.rs`: the argument checks, then the MRP check, ends the chain of skips while paused; rustdoc with "Needs MRP"; the protocol table in the rustdoc of `AppleTv` if it names the queue call
- [ ] 2.4 The fake device in `crates/ratv/tests/support/mrp_device.rs` can answer a given command with a send error or a chosen handler status; it decodes the queue plist for the tests
- [ ] 2.5 Tests in `crates/ratv/tests/mrp.rs` for each scenario of the `playback-control` delta: `AppleMusicSongs::new` (no album, `start` 0), `start` 0 (two commands, `sendOptions` 1, the Music path, `PQip` true, the ids in order), another active app with `start` 0 and with `start` 2 (the Music path on every command), 500 songs with `start` 499 (four commands), `start` 5 (four commands in order, `PQip` false, offset 5, `sendOptions` 0 and the Music path on the two later commands), empty list, 501 songs, `start` after the last song (nothing sent), 501 songs with `start` 600 (`Argument::Songs`), a new `commandID` on each command, a refused `PrepareForSetQueue`, a refused `SetPlaybackQueue`, a refused `PlayItemInPlaybackQueue`, a refused `Play`
- [ ] 2.6 Tests in `crates/ratv/tests/both.rs` for the `apple-tv-handle` delta: the call on a handle with MRP, on a handle without MRP, and an empty list on a handle without MRP; a skip while paused after the call starts from the position that the device reports, not from the last seek

## 3. Device test, docs and checks, needs phases 1 and 2

- [ ] 3.1 The example `remote` (`crates/ratv/examples/remote.rs`) gets a command that calls `play_apple_music_songs` (song ids, optional album id, start index) and logs the time of each call; the file comment names it
- [ ] 3.2 Test with a real Apple TV, each run approved by the maintainer: `start` 0 with an album; `start` above 0 (Open Question 1 and 4); the last song of a list of 12 (Open Question 2); a start index while another app plays (Open Question 3); a list of 500 songs (Open Question 5); several songs without an album id and songs of two albums (Open Question 6); a start index while the Music app is closed (Open Question 7); a song id that is not valid; "previous" after a start index reaches the song before. Note the model and the tvOS version, write the answers into `design.md`, and change the design, the specs and the code if the device differs
- [ ] 3.3 `crates/ratv/README.md`: the feature list ("What it does"), the protocol table if it names the queue call, a short usage text, and "Not supported" names only movies and shows; the README doctest passes
- [ ] 3.4 `docs/device-notes.md` (what the device did: another app is paused, the Music app stays in the background, a bad id clears the queue, the tested tvOS version) and `docs/protocol-notes.md` (the form of the two commands, the plist and the track list, the source, what is not known)
- [ ] 3.5 `docs/ARCHITECTURE.md` if a table or a diagram there names the queue calls
- [ ] 3.6 `CHANGELOG.md` entry
- [ ] 3.7 Decide with the maintainer whether `crates/ratv/examples/music_queue_probe.rs` stays
- [ ] 3.8 Run the verification lines of the project context
- [ ] 3.9 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate play-apple-music-songs --strict --no-interactive` passes

## Workflow follow-up

- Archive the change in its own commit right after the work commit, when no device task is open. At the archive, add the new call to the `## Purpose` of the living `playback-control` spec and to its row in `openspec/README.md`: it starts given Apple Music songs in the Music app.
- Tell the Apple TV driver session the commit, the signature of the call and its errors.
