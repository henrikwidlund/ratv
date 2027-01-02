# Changelog

All notable changes to this project are listed in this file.
The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

First release, version 0.1.0.

No version was released before this one. **BREAKING** marks a change that
breaks code written against an earlier commit of the repository. "At commit
`3be1bcb`" names the state of the repository on 2026-12-24.

### Added

**Overview**

- `AppleTv`: one handle that connects with Companion, and with MRP over
  AirPlay 2, and uses the protocol that supports each method. `connect_missing`
  connects a closed protocol again, or one that did not connect.
- `AppleTv::from_clients` makes a handle from clients that were connected
  on their own. `is_open` and `connect_error` give the state of one
  protocol. `is_connected` is true until one of the connected protocols
  closes.
- The crate root exports the Companion types that `AppleTv` returns:
  `Account`, `App`, `AppDetails`, `AttentionState`, `MediaControlFlags` and
  `TextField`. They are also in `ratv::companion`.
- Sans-IO protocol crates: `ratv-codec`, `ratv-hap`, `ratv-companion`,
  `ratv-airplay`, `ratv-mrp`, `ratv-discovery`.
- Features `companion`, `mrp` and `discovery` (on by default), `opus` and
  `sensitive-logs`.
- Platforms: Linux, macOS and Windows, on x64 and arm64.
- Minimum supported Rust version: 1.100.
- API docs on docs.rs show the features that each item needs.

**Discovery and pairing**

- Discovery: mDNS scan over IPv4 and IPv6, scan of given addresses when
  multicast is blocked, `scan_until` to end early.
- Pairing with the PIN that the TV shows. On the tested tvOS
  versions, credentials from Companion pairing also work for MRP.
- A unicast scan waits up to 100 ms after an answer before it asks for
  missing records.
- Discovery asks for the records of an instance name that has a dot.
- A DNS name label over 63 bytes is cut at a char boundary, so it stays
  valid UTF-8.
- Discovery asks for all missing records in each round, in queries of at
  most 1200 bytes each.
- A scan repeats the service query each second, also while records are
  missing. It then finds a device whose first answer was lost.
- `Device::output_uid` is AirPlay `psi`, or `pi` when there is no `psi`.
- `ratv_discovery::Collector` keeps at most 1024 instances, 1024 hosts and
  16 addresses for each host. More entries are ignored.
- Pairing fails with `Error::InvalidArgument(Argument::Name)` if
  `PairOptions::name` has a control character.
- `PinPrompt::finish` fails with `Error::InvalidArgument(Argument::Pin)`
  and sends nothing if the PIN is empty or has a character that is not a
  digit from 0 to 9. A typo then does not send a wrong proof to the
  device, which can make the device refuse new tries for a time.
- `ratv::is_valid_pin` checks a PIN by the same rule, before `finish` uses
  up the prompt.
- `PinPrompt::finish_with_password` finishes a pairing with the AirPlay
  password as the secret, over Companion and over AirPlay. A TV with
  "Require Password" on in its AirPlay settings shows no PIN. An empty
  password fails with `Error::InvalidArgument(Argument::Password)` and
  sends nothing.
- A scan with no service types in `ScanOptions::services` returns an
  empty list at once, as a scan with no targets does.
- `Device::airplay_password_required` says whether the device asks for an
  AirPlay password ("Require Password" in its AirPlay settings), from bit
  `0x80` of the AirPlay `flags` TXT value. A host can ask the user for the
  password before it connects.
- `Device::pairing_disabled` says whether "Allow Access" in the AirPlay
  settings of the device is "Only People Sharing This Home", from the
  AirPlay `acl` TXT value, or from bit `0x04` of the Companion `rpFl` TXT
  value when the device has no `acl` value in a known form.
  Pairing fails then, so a host can tell the user to change the setting.

**Remote control**

- Remote control: buttons, playback, seek, skip, fast forward and rewind,
  playback speed, shuffle and repeat, chapters, rating, like and dislike,
  app switcher, control center, power, volume, text input, touch.
- `AppleTv::key_down` holds a key until the returned `KeyHold` is released
  or dropped, for a hold of unknown length. The release goes over the
  protocol of the press and skips the outbox size limit.
  `companion::Client::button_down` and `mrp::Client::button_down` do the
  same for one protocol.
- The device does not answer the Companion Screensaver button. So every
  call that sends it (`AppleTv::key`, `press`, `click`, `hold`,
  `double_tap`, `key_down` and its release, and the matching
  `companion::Client` calls)
  only queues it, and `Ok` means only that. These calls do not wait for an
  answer and do not count toward `ClientOptions::max_silent_timeouts`.
- When a Companion `double_tap` fails or its future is dropped, a release
  is queued, unless its first press was not sent.
- **BREAKING**: `Key::PageUp` and `Key::PageDown` send the Companion key
  codes 15 and 16, which Apple names Page Up and Page Down. At commit
  `3be1bcb` they sent 18 and 19, the Mute and Power codes. The new
  `Key::Mute` sends 18 and the new `Key::Power` sends 19. `Key::ChannelUp`
  and `Key::ChannelDown` are removed: use `Key::PageUp` and
  `Key::PageDown`, which send the same codes. A caller who opened Control
  Center with `Key::PageDown` calls `control_center`, which presses
  `Key::Power`. `Key::Mute` uses Companion, else the MRP button `Mute`.
  `Key::Power`, `PageUp`, `PageDown` and `control_center` need Companion.
- A Companion `press` (`AppleTv::press`, `companion::Client::press`)
  queues the key down event and the key up event together, as the iPhone
  remote does. It does not wait for the answer to the down event before it
  sends the up event. Both are sent or neither. An MRP `press`
  (`mrp::Client::press`) also queues both events together, so a `press`
  that fails with `Error::Closed` or `Error::QueueFull` sent no event.
- `AppleTv::click` and `companion::Client::click`: a key as one message
  over Companion (`_hidC` with `_hBtS` 0). The device makes key down and
  key up from it, so no release is sent. Over MRP, `AppleTv::click` is a
  press (down and up). As a press does, a Menu click ends a held Siri
  session, a click of Sleep or Wake sets or clears the sleep start, and a
  Screensaver click is only queued.
- **BREAKING**: `tap` on `AppleTv` and `companion::Client` takes no
  coordinates. It presses Select (key down and key up), as the iPhone
  remote does for a tap, and sends no touch event. It waits for the answer
  of the device, so `Ok` means that the device answered, and a device that
  does not answer gives an error. For a touch at a point, call
  `companion::Client::touch` with `TouchPhase::Began` and then with
  `TouchPhase::Ended`.
- **BREAKING**: `companion::TouchPhase` has Apple's names: `Began`,
  `Moved`, `Stationary`, `Ended` and `Canceled`. The `ratv-companion`
  entry under "Protocol crates" has the old name of each.
- `AppleTv::swipe_direction` and `companion::Client::swipe_direction`,
  with the new enum `SwipeDirection`: a swipe in the form of the iPhone
  remote. Each direction has a fixed start point. The distance is in touch
  areas (0.0 to 8.0), and a long swipe is split into strokes.
- `swipe` sends its moves with the touch phase 2 (`Moved`), as the iPhone
  remote does. At commit `3be1bcb` it sent them with phase 3.
- Touch coordinates are cut toward zero, not rounded: 0.9999 is sent as
  999 of 1000 units.
- The time of a touch event (`_ns`) is the time since the library first
  used its touch clock in the process. It does not start again with a new
  connection.
- `AppleTv::play_pause` in the screensaver, with an open Companion
  connection: sends Menu at once to wake the device and does not toggle.
  Right after the MRP connect, it then waits for the app's command list
  (`ClientOptions::state_wait`), so that the now playing state is current.
  If playback is paused, it then resumes it as `play` does. If several
  calls run at the same time, only one wakes the device; the others toggle.
- `AppleTv::wait_for_state`: right after the MRP connect, waits for the
  app's command list as playback calls do, at most
  `ClientOptions::state_wait` after the connect. Call it before a check like
  `NowPlaying::accepts_rate` or `listed`, so that the check and the call use
  the same list.
- `ClientOptions::skip_only_apps` (bundle ids): for these apps,
  `begin_fast_forward` and `begin_rewind` skip when the app lists skip. The
  default has Disney+.
- `AppleTv::skip` seeks while the item is paused, because the Apple TV app
  on tvOS 27.2.1 drops skips after a pause. Fast skips build on the last
  seek, so held and fast skips keep moving the position. Apps in
  `skip_only_apps` keep the skip. `ClientOptions::seek_skips_while_paused`
  (on by default) turns this off. The app can start playback after a skip
  or seek while paused.
- `ClientOptions::play_pause_key_when_nothing_plays` (off by default): when
  nothing plays, `AppleTv::play_pause` presses the `PlayPause` key, which
  goes to the app on the screen. The MRP command can start a song of the
  Music app behind another app then, or do nothing.
- While paused, a skip right after a `next_chapter` or `previous_chapter`
  that seeks builds on the chapter start, as after `seek`.
- Audio and subtitle languages: turn on and off, turn off subtitles.
- Play queue (`NowPlaying::up_next`): read the items after the current one
  and play one with `play_queue_item`.
- `play_apple_music_songs` on `mrp::Client` and `AppleTv` replaces the
  queue of the Music app with songs of the Apple Music catalog and plays
  one of them. `mrp::AppleMusicSongs` holds the song ids (at most
  `mrp::MAX_QUEUE_SONGS`, 500), an album id and the index of the song to
  start with.
  - The Music app plays in the background, also when another app is on
    the screen.
  - A start index above 0 is reached with moves of at most 50 songs,
    300 ms apart. A move that the device refuses is sent again, at most
    10 times in one call.
  - A song list that is empty or too long fails with
    `Error::InvalidArgument(Argument::Songs)`, a start index that is not
    in the list with `Argument::StartIndex`. A step that the device does
    not run fails with `Error::CommandFailed` (`handler_status` 2 for a
    list with one song id that the device does not know); the later steps are not sent.
  - `ratv-mrp`: `messages::prepare_for_set_queue`,
    `messages::set_music_queue` and `messages::for_music` build the
    commands.
- Output devices: list (`Volume::outputs`), set, add and remove, and set
  their volume.
- Apps: list, launch, open a URL. Accounts: list and switch.
- `app_details(index)` on `companion::Client` and `AppleTv` gives one app
  with its image (the PNG icon, as the device sent it), type and genre, and
  the number of apps of the device. It sends the request of the iPhone
  remote (`FetchLaunchableApplicationsEvent` with a range) and asks for one
  app per call.
  `App` has the new fields `image`, `app_type` and `genre`; they are `None`
  in the result of `apps`.
- `launch_app` sends the request `LaunchApp` first, as the iPhone remote
  does, and falls back to `_launchApp` when the device has no handler for
  it. It returns `Ok` for an app that the device does not have: tvOS 27.3
  reports no error for it and opens nothing.
- `mrp::Client::set_volume` and `set_muted` use the output device UID of
  the last device info that the device sent. When the UID changes to
  another UID, the client asks the device for the volume again.
- **BREAKING**: `mrp::Volume::capabilities` is a `VolumeCapabilities` flag
  set (`RELATIVE`, `ABSOLUTE`, `ADJUSTMENT`, `MUTE`), not an `i32`. The raw
  value is `capabilities.map(|c| c.0)`.
- `mrp::Volume::level`, and the volume of the device's own entry in
  `outputs`, are `None` when the capability flags lack `ABSOLUTE`, for
  example with HDMI-CEC audio. Before, they showed 0.0.
- The bit layout of the volume capability flags in the rustdoc of
  `ratv_mrp::proto::VolumeControlAvailabilityMessage` is fixed.
- **BREAKING**: `text` on `AppleTv` and `companion::Client` returns the
  whole text of the focused text field, before and after the cursor.
  Before, it returned only the text before the cursor. The new
  `text_field` gives both parts.
- `text_field` on `AppleTv` and `companion::Client` returns the new
  `TextField`: the text before and after the cursor, the title and the
  secure flag of the focused text field. The new `delete_text(count)`
  deletes characters before the cursor; it counts grapheme clusters, as
  the Apple TV does. In the password dialog of Settings (tvOS 27.3), a
  delete of an emoji or of a combined character removes only a part of
  it. The new `Event::TextInputChanged` tells that the
  focused text field changed. The text events carry no text.
- New dependency `unicode-segmentation`, with the feature `companion`.
- The Companion connect registers `_tiStarted`, `_tiStopped` and `_tiC`,
  each with its own `_interest` event, right before `_tiStart`, and the
  close removes them. So `Event::TextInputStarted` and
  `Event::TextInputStopped` come on tvOS 27.3, which sends the text
  events only after their registration.
- The Companion text calls keep one text session for a connection. No
  text call sends `_tiStop`, and a text call sends `_tiStart` only while
  the session is not started. The library keeps the focused text field
  from what the device sends, so `text` and `text_field` send no request.
  Each change sends one `_tiC` event; `set_text` and `clear_text` send a
  delete count with the length of the kept text, and no `textToAssert`.
  The text calls can run at the same time.
- Companion media control has the form of the iPhone remote, the status
  form: the connect registers `MediaControlStatus` and sends
  `FetchMediaControlStatus`. When the device answers it without an error
  within the connect step limit, `media`, `volume` and `set_volume` of
  `companion::Client` send `MediaControlCommand`, the flags of
  `media_controls` and `Event::MediaControl` come from that answer and
  from `MediaControlStatus` events, and `refresh` asks for the flags with
  `FetchMediaControlStatus`. Else the connection uses the legacy form:
  commands as `_mcc`, flags from `_iMC` events. The form is set at connect
  and does not change while the connection is open. A command that fails
  is not sent again in the other form.
- Behavior change on a device that uses the legacy form, for example one
  with an older tvOS version that does not know the fetch: the first
  media control flags can come after `connect` returned, as an
  `Event::MediaControl`, so `media_controls` can be `None` right after
  `connect`. At commit `3be1bcb` the flags were usually there when
  `connect` returned.
- `toggle_captions` on `AppleTv` and `companion::Client` turns the
  captions of the playing item on or off, as the captions button of the
  iPhone remote does. It needs Companion. It sends the request
  `ToggleCaptions` with the other state than
  `NowPlaying::captions_enabled` of Companion. A device with a source
  version before "600.20" gets media control command 13 with the setting
  "toggle"; this form was not tested on a device.

**Power and now playing**

- `last_power_state` on `AppleTv` and `companion::Client`: the last known
  power state. Reading it sends no request. Each power state event sets it,
  also an event with an unknown state. A fetch answer (at connect, from
  `refresh` or from `power_state`) sets it only if no event and no known
  answer came before. An unknown fetch answer is not stored, so a later
  answer can still set it.
- `refresh` on `AppleTv`, `companion::Client` and `mrp::Client`: asks the
  device for its state again, for example after the host was asleep.
  Companion asks for the media control flags and now playing, MRP for the
  current item. An error answer from the device counts as success. If the
  device did not answer the Companion now playing fetch during connect,
  `refresh` asks for the power state and not for now playing. If the
  power state fetch got no answer either, `refresh` only asks for the
  flags and `companion::Client::refresh_checks_connection` is false.
- `turn_on` waits until 6 s have passed since the sleep started, because
  tvOS 27 ignores an earlier wake. The sleep start is the first `turn_off`
  or Companion `press` or `click` of the Sleep key that worked, or asleep
  event, after the last awake, screensaver or idle event, or `turn_on` or
  Wake key `press` or `click` that worked 6 s or more after the start. On a
  closed connection, `turn_on` fails at once with `Error::Closed`.
- `turn_on` presses Wake again when the device stays asleep: tvOS 27.3
  sometimes ignores a Wake, for example when the sleep started right
  after a wake. When the last power state is asleep at the Wake of
  `turn_on`, Wake is pressed again every 10 s while the state still reads
  asleep, at most 3 times. `turn_on` does not wait for this.
- Now playing: title, artist, state, rate, position, duration, artwork,
  audio and subtitle languages, chapters, and the extra fields of the Apple
  TV app (genre, age rating, season, episode, episode title). MRP data
  merged with state and position from Companion, which change sooner.
  Companion data only when MRP is not connected. Empty after Home when
  nothing plays.
- `NowPlaying::subtitle_languages` holds only the options the device
  lists. Automatic subtitles (`subtitles_auto`, `SubtitleState::Auto`) can
  be current without an entry: on tvOS 27.2 the Apple TV app reports them
  for a new item, but has no such menu option and refuses them in
  `enable_language`.
- Now playing helpers for callers that keep their own fields. The
  `NowPlaying` methods `position`, `subtitle_state`, `listed`,
  `next_chapter_jump` and `previous_chapter_jump` call them.
  - `mrp::position`: the position at the time `now`. A timestamp after `now`
    counts as `now`. `None` if `now` is not finite.
  - `mrp::subtitle_state`.
  - `mrp::listed`: whether the app's command list has a command, `None`
    without a list.
  - `mrp::same_rate`: true if two rates differ by less than 0.01.
  - `mrp::next_chapter_jump` and `previous_chapter_jump`, see below.
- `NowPlaying::next_chapter_jump` and `previous_chapter_jump` give what
  `AppleTv::next_chapter` and `previous_chapter` do (`mrp::ChapterJump`):
  send the command if the app supports it (`NowPlaying::supports`), else
  seek to a chapter start. `can_next_chapter` and `can_previous_chapter`
  are true when a jump exists, so a caller can show the chapter buttons
  with the same rule. `AppleTv` uses the MRP value, so a check on the
  merged now playing can differ a bit near a chapter start, and it is
  empty when nothing plays after Home.
- `mrp::skip_interval` and `NowPlaying::skip_interval`: the app's skip
  interval only if it is in the range of positive normal 32-bit floats:
  from `f32::MIN_POSITIVE` to `f32::MAX`. Else 10 s.
- `companion::NowPlaying::position` uses the same rule as `mrp::position`:
  a timestamp after `now` counts as `now`, `None` if `now` is not finite,
  and the position stops at a duration greater than 0.
- `mrp::AudioTier` for `AudioFormat::tier`.
- `AppleTv::now_playing_known`: true when now playing holds data from the
  device. `wait_now_playing_known` waits for it, with a time limit. While
  MRP is open, it is true once MRP sent its first value, which waits for
  the state that the device sends at connect.
- `artwork` on `AppleTv` and `mrp::Client`: the image of the current item
  in a given size.
- `media_controls`, `siri_enabled` and `guide_supported` on `AppleTv` and
  `companion::Client`: which media controls the now playing app supports,
  whether Siri is on, and whether the Guide button does something on the
  current screen.
- `MediaControlFlags::is_empty`, and `NowPlaying::known_duration` (MRP and
  Companion): the duration only if it is above 0.
- **BREAKING**: the `MediaControlFlags` constants are of type
  `MediaControlFlags`, not `u32`. `contains` takes a `MediaControlFlags`,
  and `|` joins flags.
- `position_at` on `mrp::NowPlaying` and `companion::NowPlaying`: the
  position at a `SystemTime`, with no conversion to MRP time by the caller.
- `mrp::system_time` converts MRP time to a `SystemTime`, the reverse of
  `mrp::cocoa_time`. `companion` gives both under the same names.
- An archived field that is not sent (`$null`) reads as not set, not as
  the text `$null`.

**Siri**

- Siri voice input as Opus packets, or as PCM with feature `opus`.
- **BREAKING**: `Siri::send` takes a `&[u8]`. Over Companion, a send that
  sends no event allocates nothing once its buffers have grown. Over MRP
  it copies the packet; to keep a packet without a copy, use
  `mrp::Siri::send`, which takes `impl Into<Bytes>`.
- `ended` of `Siri` and `companion::Siri` takes `&self`. `Debug` of
  `Siri`, `companion::Siri` and `mrp::Siri` shows counts and flags, not
  the audio.
- Over Companion, Siri follows the iPhone remote:
  - `start_siri` sends a click and a press of the Siri key before
    `_siriStart`. `finish` and the drop of `Siri` send the key up, then
    `_siriStop`.
  - `start_siri` does not wait for the answer to `_siriStart`. An error
    answer, or no answer within the timeout, fails the next `send`,
    `push_pcm` or `finish` with that error; Siri is still released.
  - `_siriStart` and `_siriStop` send `_vtDurMs` and `_vtTwoShotSec` as
    64-bit floats, and each audio event sends its level as a 32-bit float.
  - The level of an audio event is measured from the samples of
    `push_pcm`. For packets from `send` it is 1.0, or the value of
    `set_gain` on `Siri` and `companion::Siri`.
  - `companion::SiriOptions::ptt_flags` sends `_pttEligible` as boolean
    true and no `_isVT`, as tvOS does. On tvOS 27.3 with Siri AI off,
    Siri opens with this option but gives no answer.
  - When Companion reported that the device is asleep, `start_siri` clicks,
    presses and releases the Siri key, sends no `_siriStart`, and fails
    with `Error::SiriAsleep`. `AppleTv::start_siri` does not use MRP then.
  - A Menu key press or click while Siri is held sends `_siriStop` first.
    `ended` is then true, and `finish` sends only the key up.
  - `_siriEndpoint` gets the error answer of a request without a handler
    (`_ec` 58822 in `RPErrorDomain`, no `_i`), because the iPhone remote
    has no handler for it. An endpoint does not end the session: `ended`
    is true only after a Menu press or click, audio given after the
    endpoint is sent, and `finish` and the drop still send `_siriStop`.
    `Event::SiriEndpoint` of `companion::Client::events` tells when the
    device stopped listening.
  - The connect sends `FetchSiriStatus`. Its answer sets `siri_enabled`
    when it can be read, else the system information does.
- Over MRP, after `send` or `push_pcm` failed with
  `Error::SiriNotRecording`, `finish` also fails with it when no audio was
  kept or sent after that. That give-up also drops the samples of a
  `push_pcm` frame that is not full yet.

**Connections and options**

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
  `StallTimeout`, `WriteTimeout`), and pairing if `PairOptions::timeout`
  is zero.
- `ClientOptions::write_timeout` limits each write on an open connection
  (default 10 s).
- `ClientOptions::airplay_password` (`Option<SecretString>`, default
  `None`): the AirPlay password of a device with "Require Password" on.
  The MRP connect answers the password challenge of the device with it
  (Digest with MD5). With `AppleTv`, a device that asks for the password
  leaves the handle with Companion only; `connect_missing` with the
  password in the options connects MRP. The password is never logged, and
  `Debug` of `ClientOptions` does not show it. With an empty password,
  every connect call fails with
  `Error::InvalidArgument(Argument::Password)` and sends nothing.
- `ClientOptions::connect_timeout` limits each connect step. `None` (the
  default) uses `timeout`. If `stall_timeout` is set and is shorter, a
  connect starts again, one time, when a step gets no answer in that
  time. With `max_silent_timeouts` (default 2), Companion closes the
  connection after that number of requests in sequence get no answer while
  the device sends nothing. `0` never closes it.
- A Companion connect that fails because the connection closed during
  the requests after pair-verify gives the reason of the close, for
  example `Error::Timeout` for a write that hit `write_timeout`. The
  `stall_timeout` retry then works as with MRP.
- `closed` on `AppleTv` and the clients waits until a connection closes and
  gives the reason. `AppleTv::closed_protocol` waits only on open protocols
  and says which one closed. When the background task of a connection
  panics, the reason is `Error::TaskPanicked`.
- `companion::Client::connect_stream` and `companion::pair_stream` use a
  stream that the caller opened.
- `Siri` and `Endpoints` are `#[non_exhaustive]`. Make `Endpoints` with
  `Endpoints::new`; a struct literal does not compile. A `match` on `Siri`
  needs a wildcard arm.
- An empty frame on an encrypted Companion connection is accepted.
- The Companion connect sends its start messages in the order of the
  iPhone remote: `_systemInfo`, `_sessionStart`, `TVRCSessionStart`, then
  each event registration next to its fetch. `_touchStart`, the text
  registrations and `_tiStart` follow the `TVRCSessionStart` answer, an
  error answer, or the end of the connect step limit. One limit holds for
  all start requests.
- The Companion connect registers each event with its own `_interest`
  event, with one name. It registers `SiriStatus` too. It does not
  register `_siriEndpoint`, as the iPhone remote does not;
  `Event::SiriEndpoint` comes when the device sends the request.
- The Companion transaction id starts at a random 32-bit value and skips
  0. The own session id in `_sessionStart` comes from one counter of the
  process that starts at 1 and skips 0; each connect try that gets past
  pair verify takes the next one.
- A Companion request of the device that the library does not know gets
  the error answer of a request without a handler, as the iPhone remote
  sends it. This answer is dropped when the send queue is full; the answer
  to `_siriEndpoint` is not.
- Companion `close` sends the close messages of the iPhone remote before
  `_sessionStop`: `TVRCSessionStop`, one `_interest` event each that
  removes `SupportedActions`, `NowPlayingInfo`, `SiriStatus` and
  `MediaControlStatus`, and `_iMC` in the legacy media control form,
  `_tiStop` when the text session is started, and `_touchStop` with the
  touch id of the connect, when the connect got one. It waits at most 2 s
  for their answers, within `timeout`. The drop of the last clone and a
  connect that fails after the session started send the same messages
  without a wait. `_sessionStop` has no `_srvT` and has `_btHP` 0. The
  close messages are sent once for a connection, also when `close` is
  called twice.
- The Companion close messages remove seven registrations: the four
  above, then `_tiStarted`, `_tiStopped` and `_tiC`, right before the
  place of `_tiStop`, when the connect queued their registration.
- A `connect` future of `companion::Client` that is dropped after the
  library read a valid `_sessionStart` answer (no error, with a session
  id) within the connect step limit sends the close messages of the state
  at the drop, so the device session ends. A `_sessionStart` answer that
  the library reads after that limit makes `connect` fail with
  `Error::Timeout`.

**Errors**

- `Error` helpers: `is_closed`, `is_refused`, `is_network_down`,
  `is_timeout`, `is_not_reading`, `is_transient`, `is_auth`,
  `is_other_device`, `is_rejected`, `is_too_large` and `is_not_sent`.
  - `is_transient`: true if the same call can work when it is tried again
    later.
  - `is_not_reading`: true when the device does not read what is sent
    (`SendTimeout` or `QueueFull`).
  - `is_network_down`: also true when the system reports that the device is
    down (`EHOSTDOWN`), for example on macOS when the device sleeps.
  - `is_closed`, `is_refused`, `is_network_down`, `is_timeout`,
    `is_not_reading`, `is_transient`, `is_auth` and `is_other_device` also
    check the cause of a failed pairing step. `Error::root_cause` gives that
    cause.
- `Error::mrp_device_code` gives the code of an MRP device error.
  `mrp::ErrorCodes` names the codes, for example
  `CouldNotFindNowPlayingClient` from `artwork` when no app plays.
- `Error::CaptionsUnknown`: `toggle_captions` sent nothing, because the
  device did not say whether captions are on. `is_not_sent` is true for
  it.
- `Error::is_password_required` and `Error::is_password_rejected` (feature
  `mrp`): the MRP connect failed because the device asks for the AirPlay
  password and none is set, or because it did not accept the password.
  `is_rejected` is true for both; `is_auth` and `is_transient` are false.
  A connect to a device with "Require Password" on, without a password,
  gives `Error::Airplay(PasswordRequired)`, not
  `Error::Airplay(Status(401))`.
- `Error::is_password_locked` (feature `mrp`): the MRP connect failed
  because the device has locked the check of the AirPlay password. An
  Apple TV did this after 7 connects in a row with a wrong password.
  `is_rejected` is true for it; `is_auth` and `is_transient` are false. A
  connect request with the password answer that gets status 453 gives
  `Error::Airplay(PasswordLocked)`, not `Error::Airplay(Status(453))`.
- `Error::is_access_denied`: a pairing start or an MRP connect failed
  because "Allow Access" in the AirPlay settings of the device is "Only
  People Sharing This Home". Pairing again does not help; `is_auth` and
  `is_transient` are false. The errors, seen on an Apple TV 4K with tvOS
  27.3.1: an MRP connect whose pair-verify M1 gets status 200 and an empty
  body gives `Error::Airplay(AccessDenied)`, not
  `Error::Hap(UnexpectedState { .. })`. An AirPlay pairing start that gets
  status 403 gives `Error::Airplay(AccessDenied)`, not
  `Error::Airplay(Status(403))`. A Companion pairing reply with an error
  code or a message and no pairing data gives the device error
  (`ratv_companion::Error::Device`) as the cause of the pairing step, not
  a pairing reply error for the field `_pd`; the helper is true for the
  code 58760.

**MRP as iOS**

- MRP follows the media remote service of iOS (`mediaremoted`, read from
  the code of iOS 27.3.1). `docs/protocol-notes.md` lists the
  differences that stay.
  - The device info of the client has the values that iOS sends: the
    bundle id `com.apple.mediaremoted`, no bundle version, 139 as the
    last supported message type, no `supportsExtendedMotion`, shared
    queue version 3, and the system apps `com.apple.Music`,
    `com.apple.podcasts` and `com.apple.iBooks`.
  - The updates request asks for no artwork updates and no keyboard
    updates. `NowPlaying::artwork_id` and `artwork` work as they did. A
    receiver of `mrp::Client::messages` can get fewer messages: the
    device may stop sending artwork and keyboard messages.
  - Each sent message has a new UUID as unique identifier. The request
    identifier of a request is a new UUID, not a counter. Answers match
    in upper and lower case.
  - A command (`command`, `seek` and the other playback calls) has a new
    UUID as `commandID`, `sendOptions` 0 and, if an app is active, the
    player path of the active player. `mrp::Client::request` and `send`
    send a message as given.
  - The queue requests of `refresh`, `artwork` and the client itself have
    field 13, a new UUID as `requestID` and, if an app is active, the
    player path.
  - `mrp::Client::set_volume`, `set_muted` and `set_output_volume` send
    with a request identifier. They do not wait for an answer; an answer
    goes to `messages`.
  - `close` and the drop of the last clone send the connection state
    `Disconnected` after the rest of the outbox and before TEARDOWN.

**Own messages**

- Own messages: `companion::Client::request` and `send_event` take any
  `companion::Outgoing`. `companion` exports `Message`, `MessageType`,
  `Outgoing` and the OPACK module (`companion::opack`); write the content
  with `opack::Encoder`, and `Message::field` returns an `opack::Value`.
  `mrp::Client::request` and `send` take any `mrp::Payload`; the message
  types are in `mrp::proto`. An MRP message over 4 MiB after encoding
  fails with `Error::InvalidArgument(Argument::MessageSize)`
  (`is_too_large`) and is not sent.
- `companion::Client::events` gives the device events, and
  `mrp::Client::messages` gives each received MRP message.

**Logs**

- Logs with `tracing` when feature `companion`, `mrp` or `discovery` is on,
  with a `session` span (level `error`) for each connection and pairing, and
  for `AppleTv::connect` and `connect_missing`. A `warn` line keeps the
  span fields when the filter is `info` or `warn`. Titles, account names,
  text input and the fields of MRP messages sent and received during Siri
  are in the logs only with feature `sensitive-logs`.
- `Debug` of `companion::Client`, `mrp::Client` and `AppleTv` shows the
  outbox length, not the queued messages, also with `sensitive-logs`.

**Protocol crates**

- **BREAKING** (`ratv-companion`, and its re-export
  `ratv::companion::MediaControl`): `message::MediaControl` has the new
  variant `SetCaptionSettings(CaptionSetting)`, command 13. Code that
  matches every variant needs a new arm.
- `ratv-companion`: new `message::ToggleCaptions`,
  `message::CaptionSetting` (also as `ratv::companion::CaptionSetting`)
  and `message::has_toggle_captions`, which reads from a `_systemInfo`
  answer if the device has the request `ToggleCaptions`.
- **BREAKING** (`ratv-companion`): `message::SiriAudio` has the public
  field `gain`, the level of the event, sent as a 32-bit float.
- **BREAKING** (`ratv-companion`): `message::SiriEndpointReply` is
  `message::NoHandlerReply`. It answers every request of the device that
  has no handler.
- **BREAKING** (`ratv-companion`): `message::TouchStop` has the field `id`,
  the touch id of the `_touchStart` answer, sent in `_i`.
- **BREAKING** (`ratv-companion`): `message::HidCommand` has Apple's names
  for the codes 15, 16, 18 and 19: `PageUp` (15), `PageDown` (16), `Mute`
  (18) and `Power` (19). `PageUp` and `PageDown` were 18 and 19.
  `ChannelIncrement` and `ChannelDecrement` are removed: use `PageUp` and
  `PageDown`, which have the same codes.
- **BREAKING** (`ratv-companion`): `message::TouchPhase` has Apple's names
  for the five touch phases: `Began` (1, was `Press`), `Moved` (2, new),
  `Stationary` (3, was `Hold`), `Ended` (4, was `Release`) and `Canceled`
  (5, was `Click`). The values on the wire are the same.
- **BREAKING** (`ratv-companion`): `text_input::payload` and
  `TextPayload` (with `TextDocument` and `TextTraits`) replace `session`
  and `TextSession`. `payload` reads the `_tiStart` answer and the
  `_tiStarted` and `_tiC` events. `text_input::edit_text` with `TextEdit`
  replaces `insert_text` and `clear_text`. New
  `message::event::TEXT_INPUT_CHANGED` and
  `message::Event::TextInputChanged`.
- `ratv_companion::message::encode` writes `_btHP` false for a request, as
  the iPhone remote does. Events and responses get none.
- `ratv_companion::message`: `TvRemoteSessionStop` (`TVRCSessionStop`) and
  the reader `touch_start_response`, which gives the touch id of a
  `_touchStart` answer.
- `ratv_companion::message::SystemInfo` writes `_sv` "715.2", `_clSrv`
  "com.apple.tvremoteservices", and `_idsID` as text when the id is valid
  UTF-8, else as data. `SessionStart` writes `_btHP` false in its content.
  `SessionStop` writes `_sid` and `_btHP` 0, and no `_srvT`.
- `ratv_companion::message::encode` writes no `_i` for a response, as the
  responses of the device have none.
- `ratv_companion::message`: `HidClick` (a `_hidC` click, `_hBtS` 0),
  `FetchSiriStatus` and the reader `siri_status_enabled`.
- `ratv_companion::message`: `FetchMediaControlStatus`,
  `MediaControlCommand` (a `MediaControl` in the status form, with the
  keys `MediaControlCommand`, `MessageKeyVolume` and
  `MessageKeySkipSeconds`) and the reader `media_control_status`, which
  gives the `MediaControlFlags` of a `MediaControlStatus` event or of a
  `FetchMediaControlStatus` answer. `volume_response` reads
  `MessageKeyVolume` if the answer has that key, else `_vol`.
- `ratv_companion::message::Event::parse` reads a `MediaControlStatus`
  event as `Event::MediaControl`. At commit `3be1bcb` it returned `None`
  for it. A device that sends both `_iMC` and `MediaControlStatus` for one
  change gives two values; a caller that parses events itself reads one of
  the two.
- `ratv_companion::message`: `FetchAppDetails`, `AppDetails` and the reader
  `app_details_response`, and `LaunchAppById` (the request `LaunchApp`).
  `Debug` of `App` shows `image_len`, the length of the image, not its
  bytes.
- `ratv_codec::opack::Encoder::float32` writes a 32-bit float.
- `ratv_codec::time`: `cocoa_time` and `system_time` convert between a
  `SystemTime` and Apple time (seconds since 2001-01-01). `ratv_mrp` gives
  both under the same names.
- `ratv_mrp::Error` implements `Clone`, `PartialEq` and `Eq`.
- **BREAKING** (`ratv-mrp`): `encode`, `try_encode` and `encode_type` take
  a `Header` (the request identifier and the unique identifier) in place
  of an optional identifier. `Header::default()` writes neither.
- `ratv_mrp`: `UuidText` writes 16 bytes as UUID text without an
  allocation, and `Envelope::identifier_uuid` reads a request identifier
  in that form. `PlayerPathBytes` is the encoded player path of an
  `ActivePlayer` (`NowPlayingState::active_player`, with
  `active_player_version` to see a change), at most `MAX_PLAYER_PATH_LEN`
  bytes. `try_encode_with_path` appends it to a `PathPayload` (a command
  or a queue request). `messages::resolve_command` adds the command
  options and `messages::disconnected` builds the `Disconnected` state.
  The queue request builders set field 13.
- `ratv_mrp`: `active_player_version` stays when the device sends the same
  tint color again, also one with a NaN. A change between `0.0` and `-0.0`
  counts as a change.
- `ratv_mrp::try_encode` is `encode` with a size limit: over the limit it
  writes nothing and returns the length.
- Limits for data from the device:
  - A binary plist can use string bytes up to 16 times its size, or up to
    64 KiB if that is more. More gives `bplist::Error::TooManyStringBytes`.
  - An OPACK string is checked one time, also when it is referenced many
    times.
  - mDNS records with TTL 0 are not used.
- `ratv_hap::SharedSecret::derive` returns the key as `Zeroizing<[u8; 32]>`.
- `ratv_hap::kdf::hkdf_sha512` with a length `N` above 255 * 64 bytes does
  not compile.
- `ratv_hap::accessory::verified` (feature `accessory`, for tests) gives
  the client state after pair-setup M4 for a known SRP session key, so a
  test can skip the SRP step.
- `ratv_companion::Connection::send` panics if the payload is longer than
  `MAX_MESSAGE_LEN`. The `ratv` clients check the size first and give
  `FrameTooLarge`.
- `ratv-airplay`: `rtsp::Challenge::parse` reads the Digest challenge of a
  401 response, and `rtsp::Session::set_password` makes every later SETUP,
  RECORD, TEARDOWN and feedback request carry the `Authorization` header.
  New errors `Error::PasswordRequired`, `Error::PasswordRejected` and
  `Error::PasswordLocked`.
  `Debug` of `rtsp::Session` shows whether a password is set, not the hash
  or the header value. New dependency `md-5`.
- `Debug` of `ratv_companion::Connection`, `ratv_airplay::Channel` and
  `ratv_airplay::DataStream` shows buffer lengths, not content.
- `Debug` of `ratv_companion::Account` and of `TextPayload`,
  `TextDocument`, `TextTraits` and `TextEdit` in
  `ratv_companion::text_input` shows the lengths of their fields, not the
  account data or text. `Debug` of `TextField` shows lengths too.

[Unreleased]: https://github.com/henrikwidlund/ratv/commits/main
