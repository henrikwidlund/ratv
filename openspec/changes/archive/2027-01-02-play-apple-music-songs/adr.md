# ADR Review Manifest

## ADR Review Completed

- Date: 2027-01-02
- Reviewer: `@henrikwidlund`
- Change: play-apple-music-songs

## In-Force ADR Context Reviewed

- docs/adr/0002-protocol-crates-are-sans-io.md - the builders of the queue commands and of the queue data are in `ratv-mrp` and do no I/O.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - the form of the commands comes from a public capture; bunatv and pyatv have only the two command values and the option field in their `.proto` files, and no code that sends them (read on GitHub, 2027-01-01); the runs on our device decide.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - no parser of device data changes; the call also reads the nested send error of the answer, and the moves that it sends again are limited to 10 in one call.
- docs/adr/0006-parsers-are-fuzzed.md - no parser changes, so no fuzz target: the queue data is only encoded.
- docs/adr/0013-mrp-code-is-generated-and-committed.md - the track list has no `.proto` type; it is encoded by hand and no `.proto` file is added.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - the new call is MRP only, as the other queue call.
- docs/adr/0015-errors-are-typed.md - `Argument::Songs` and `Argument::StartIndex`; a refused command is `Error::CommandFailed`.
- docs/adr/0018-scope-is-a-remote-control-with-a-display.md - excludes playing a given song; ADR 0052 supersedes that part. Movies and shows stay out.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - each shipped behavior is tested on the device before the work is done.
- docs/adr/0020-playback-follows-the-apps-command-list.md - the new call does not check the command list: the list is the list of the active app, which can be another app than Music.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the call adds no log line; its messages are logged by kind, and in full only with `sensitive-logs`.
- docs/adr/0038-a-skip-while-paused-is-a-seek.md - the new call of `AppleTv` ends the chain of skips while paused, as `play_queue_item` does.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - not a quirk: the change corrects no data from the device.
- docs/adr/0040-public-values-are-typed.md - `Argument` and `AppleMusicSongs` are `#[non_exhaustive]`; the ids are `u64`.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - the call is of use to every host, not shaped for the driver.
- docs/adr/0046-mrp-follows-the-ios-mediaremoted.md - `sendOptions` 1 and the Music player path follow the capture of iOS; field 1 of the track list is not sent; `sendOptions` of the two later steps stays 0; their Music player path is a choice of ratv, not a value of iOS (it worked on the device, `design.md`, Open Question 4); the moves of at most 50 songs, the 300 ms between them and the retry of a refused move are choices of ratv from device runs.
- docs/adr/0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md - the README gets the call; what the device did goes into the device notes, the wire form into the protocol notes.

## Repository-Level ADRs Created

- docs/adr/0052-playing-given-apple-music-songs-is-in-scope.md - playing a given list of Apple Music catalog songs in the Music app is in scope; supersedes the song part of ADR 0018.

## Notes

The shape of the call, the steps of a start index (moves of at most 50 songs, 300 ms apart, a
refused move sent again) and the limit of the song list are recorded in `design.md`.
