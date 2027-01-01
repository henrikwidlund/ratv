# ADR 0052 — Playing given Apple Music songs is in scope

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted, supersedes part of ADR 0018                               |
| **Supersedes** | [ADR 0018](0018-scope-is-a-remote-control-with-a-display.md), the item "Playing a given movie, show or song", only for songs of the Apple Music catalog that play in the Music app |
| **Date**       | 2027-01-01                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), [ADR 0042](0042-ratv-stays-a-generic-apple-tv-library.md), [ADR 0046](0046-mrp-follows-the-ios-mediaremoted.md), `playback-control`, OpenSpec change `play-apple-music-songs`, [crates/ratv/README.md](../../crates/ratv/README.md) ("Not supported") |

## Context

[ADR 0018](0018-scope-is-a-remote-control-with-a-display.md) keeps "Playing a given movie, show
or song" out of the library. Its reason: playing given content is of no use without media
browsing, because a caller has no name for the content.

Two things changed for songs:

- A caller can name a song. The ids of Apple Music catalog songs come from public
  `music.apple.com` links and from the public iTunes lookup. The Apple TV driver plans media
  browsing for Apple Music.
- The device plays a list of such ids. An Apple TV 4K with tvOS 27.3.1 took the MRP command
  `SetPlaybackQueue` with a list of catalog song ids and played the songs in the Music app
  (2027-01-01). The command needs no developer license. The account, the device id and the
  token that an iPhone puts into the command were left out.

A host can send this command with `mrp::Client::request`, but it then builds the MRP message,
a binary plist and a protobuf message with no `.proto` type by itself. Each host would keep its
own copy of that code.

## Decision

**Playing a given list of Apple Music catalog songs in the Music app is in the scope of
ratv.** The library builds and sends the messages. A caller gives the song ids.

Reason: this is a decision of the maintainer (2027-01-01). Clients of the library must not
build MRP messages themselves, and the command needs no media browsing in the library and no
developer license.

**The rest of the item of ADR 0018 stays in force,** and so does the rest of that ADR. Playing
a given movie or show is not part of the library. This ADR does not add media browsing: the
host finds the ids.

**Other kinds of Apple Music content are not decided here.** Playlists, radio stations and
songs that are only in the library of a user have no capture and no device test. ADR 0018
still excludes them, so each needs a new ADR, device evidence and its own change
([ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md)).

Alternatives considered:

- **Leave the command to the host.** Rejected by the maintainer: each host would build the MRP
  message, the plist and the track list by itself. The call is of use to every host; it is not
  shaped for one host ([ADR 0042](0042-ratv-stays-a-generic-apple-tv-library.md)).
- **Take movies and shows into the scope too.** Rejected: no capture and no device test show a
  command that plays them, and the reason of ADR 0018 still holds for them.

## Consequences

**Positive**

- A host plays songs with one call and needs no MRP knowledge.

**Negative / costs**

- The form of the queue data is known only from a capture and from device tests. Apple can
  change it with a tvOS version, and the library then has to follow.
- The library has one more feature to test on a device for each tvOS version.

**Other**

- `crates/ratv/README.md` "Not supported" names only movies and shows for this item.
