# Changelog

All notable changes to this project are listed in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

First release, version 0.1.0.

### Added

- `AppleTv`: one handle that connects with Companion, and with MRP over
  AirPlay 2, and uses the protocol that supports each method. `connect_missing`
  connects a closed protocol again, or one that did not connect.
- Discovery: mDNS scan over IPv4 and IPv6, scan of given addresses when
  multicast is blocked, `scan_until` to end early.
- Pairing with the PIN that the TV shows. One set of credentials works for
  Companion and MRP.
- Remote control: buttons, playback, seek, skip, fast forward and rewind,
  playback speed, shuffle and repeat, chapters, rating, like and dislike,
  app switcher, control center, power, volume, text input, touch.
- `AppleTv::play_pause` in the screensaver wakes the device with Menu at
  once and does not toggle. Right after the MRP connect, it then waits for
  the app's command list (`ClientOptions::state_wait`), so that the now
  playing state is current. If playback is paused, it then resumes it as
  `play` does. This needs an open Companion connection. Of several calls
  at the same time, only one wakes the device; the others toggle.
- `last_power_state` on `AppleTv` and `companion::Client`: the power state
  read when connecting and updated with each power state event, also an
  unknown one, without a request. A fetch answer (at connect or from
  `power_state`) sets it only while there was no event and no known
  answer; an unknown answer is not stored, so a later answer can still set
  it. An unknown state from an event counts as set.
- Audio and subtitle languages: turn on and off, turn off subtitles.
- Play queue (`NowPlaying::up_next`): read the items after the current one
  and play one with `play_queue_item`.
- Output devices: list (`Volume::outputs`), set, add and remove, and set
  their volume.
- Apps: list, launch, open a URL. Accounts: list and switch.
- Now playing: title, artist, state, rate, position, duration, artwork,
  audio and subtitle languages, chapters, and the extra fields of the Apple
  TV app (genre, age rating, season, episode, episode title). MRP data
  merged with state and position from Companion, which change sooner.
  Companion data only when MRP is not connected.
- Now playing helpers for callers that keep their own fields:
  `mrp::position` (position at a time; a timestamp after that time counts
  as that time; `None` if `now` is not finite), `mrp::subtitle_state`,
  `mrp::listed` (whether the app's command list has a command, `None`
  without a list) and `mrp::same_rate` (true if two rates differ by less
  than 0.01).
  The `NowPlaying` methods `position`, `subtitle_state` and `listed` call
  them.
- `mrp::skip_interval` and `NowPlaying::skip_interval`: the app's skip
  interval only if it is in the range of positive normal 32-bit floats:
  from `f32::MIN_POSITIVE` to `f32::MAX`. Else 10 s.
- `companion::NowPlaying::position` uses the same rule as `mrp::position`:
  a timestamp after `now` counts as `now`, `None` if `now` is not finite,
  and the position stops at a duration greater than 0.
- `mrp::AudioTier` for `AudioFormat::tier`.
- Siri voice input as Opus packets, or as PCM with feature `opus`.
- Features `companion`, `mrp` and `discovery` (on by default), `opus` and
  `sensitive-logs`.
- Logs with `tracing` when feature `companion`, `mrp` or `discovery` is on,
  with a `session` span (level `error`) for each connection and pairing, and
  for `AppleTv::connect` and `connect_missing`. Lines at `warn` and `info`
  keep the span fields. Titles, account names, text input and the fields
  of MRP messages sent and received during Siri are in the logs only with
  feature `sensitive-logs`.
- Dropping the last clone of `companion::Client` or `mrp::Client` ends the
  session on the device and closes the connections cleanly, in the
  background, within 1 s, while the runtime runs. After a connection error
  or a failed connect, the open connections are also closed cleanly,
  within 1 s. A connect step that gets no answer drops its connections at
  once, or closes them in the background, so the next try does not wait.
  `companion::Client::close` sends the session stop also when the send
  queue is full.
- `ClientOptions::device_id` is a `MacAddress`. `MacAddress` parses
  `AA:BB:CC:DD:EE:FF` and `aa-bb-cc-dd-ee-ff` and shows upper case with `:`.
  Other text gives `Error::InvalidArgument(Argument::MacAddress)`.
- Connect fails with `Error::InvalidArgument` if a time limit in
  `ClientOptions` is zero (`Argument::Timeout`, `ConnectTimeout`,
  `StallTimeout`), and pairing if `PairOptions::timeout` is zero.
- `Error::is_transient`: true if the same call can work when it is tried
  again later.
- `Error::is_closed`, `is_refused`, `is_network_down`, `is_timeout`,
  `is_transient`, `is_auth` and `is_other_device` check the cause of a
  failed pairing step. `Error::root_cause` gives that cause.
  `is_network_down` is also true when the system reports that the device is
  down (`EHOSTDOWN`), for example on macOS when it sleeps.
- API docs on docs.rs show the features that each item needs.
- Sans-IO protocol crates: `ratv-codec`, `ratv-hap`, `ratv-companion`,
  `ratv-airplay`, `ratv-mrp`, `ratv-discovery`.
- Platforms: Linux, macOS and Windows on x64 and arm64, including
  ARM Linux boards (aarch64).
  Minimum Rust version 1.100.

[Unreleased]: https://github.com/henrikwidlund/ratv/commits/main
