# Device notes

What was tested on real Apple TV devices, what was not, and how tvOS and apps behave where it is
not what you expect. Each note gives the rule first and the test result after it.

The user docs are in the [README](../crates/ratv/README.md). Protocol details are in
[protocol-notes.md](protocol-notes.md).

Terms: Companion is the protocol of the iPhone remote. MRP is the Media Remote Protocol; it runs
over AirPlay 2. HDMI-CEC lets the Apple TV control a TV or receiver over the HDMI cable.

- [Tested](#tested)
- [Not tested](#not-tested)
- [Notes about the Apple TV](#notes-about-the-apple-tv)
  - [Captions](#captions)
  - [Now playing after Home with a paused item](#now-playing-after-home-with-a-paused-item)
  - [Power](#power)
  - [Siri](#siri)
  - [Keys](#keys)
  - [MRP touch](#mrp-touch)
  - [Volume and mute](#volume-and-mute)
  - [Apps and accounts](#apps-and-accounts)
  - [Text input](#text-input)
- [Notes about apps](#notes-about-apps)
  - [Fast forward and rewind](#fast-forward-and-rewind)
  - [Skip while paused](#skip-while-paused)
  - [Play/pause while nothing plays](#playpause-while-nothing-plays)
  - [Playback speed](#playback-speed)
  - [Shuffle and repeat](#shuffle-and-repeat)
  - [Apple Music songs](#apple-music-songs)

## Tested

Apple TV 4K (AppleTV6,2) with tvOS 26.6.1:

- All commands of the `remote` example, except `power` and `rate=<rating>`.

Apple TV 4K (AppleTV18,1) with tvOS 27.2.1:

- Now playing, playback speed, fast forward and rewind, power, Guide, Siri over Companion, the
  play queue, separate key down and up, and IPv6 for both protocols.
- `AppleTv::play_pause` in the screensaver (TV app, Disney+, HBO Max and Music).

Apple TV 4K (AppleTV18,1) with tvOS 27.3:

- Siri over Companion and over MRP. Over Companion it ran without
  `companion::SiriOptions::ptt_flags`.
- The arrows and Select with `press`, 20 times each, with no lost key.
- `click` of Select, Home, the left arrow and PlayPause over Companion, and of `Key::TopMenu`
  over MRP.
- `Key::Mute` over Companion and over MRP.
- `control_center`.
- MRP with the messages of the media remote service of iOS: connect, now playing and the commands
  in the TV app, Music and HBO Max, a paused app in the background, Siri with `send` and with
  `push_pcm`, close and connect again.
- `toggle_captions` with the request `ToggleCaptions` in the TV app and HBO Max.

Apple TV 4K (AppleTV18,1) with tvOS 27.3.1, with "Require Password" on in the AirPlay settings:

- MRP connect: no password and a wrong password give their errors. With the right password in
  `ClientOptions::airplay_password`, MRP connects, stays open for 60 s and closes.
- The TV shows no PIN.
- Pairing with `finish_with_password` over Companion and over AirPlay. Companion and MRP connect
  with the credentials of the Companion pairing, MRP with those of the AirPlay pairing.
- The TV locks the password check after wrong passwords: after 7 connects with a wrong password,
  one after the other, the next connect with a password got the AirPlay status 453. For this
  error `Error::is_password_locked` is true. How long the lock lasts is not known. In one test it
  was gone about 12 minutes later, after "Require Password" was turned off and on.

Apple TV 4K (AppleTV18,1) with tvOS 27.3.1:

- `play_apple_music_songs` with lists of 1 to 500 songs, with and without an album id, from
  the first song, from a song in the list and from the last song, while the Music app played,
  while it was paused and while another app played.

Apple TV 4K (AppleTV18,1) with tvOS 27.3.1, "Allow Access" in the AirPlay settings:

- The mDNS TXT values that `Device::pairing_disabled` reads, for each "Allow Access" setting.
- With "Only People Sharing This Home": the start of a pairing failed over Companion and over
  AirPlay, and the TV showed nothing. With credentials made earlier, Companion connected and MRP
  did not. With "Everyone" set again, both connected. `Error::is_access_denied` was true for the
  error of the MRP connect and of both pairing starts.
- A scan can show the old setting for some seconds. After a change of the setting, a scan sent
  1.5 s later had the new value of `acl` (a TXT value of the AirPlay service). After the setting
  was turned off, `rpFl` (a TXT value of the Companion service) followed about 6 s after the
  change.

A scan of a network with an Apple TV 4K (AppleTV18,1) with tvOS 27.3.1 and a Denon AVC-A10H
receiver:

- The receiver sends the AirPlay TXT value `pi` and no `psi`. `Device::output_uid` gave a UID for
  both devices in three scans.

## Not tested

- Pairing and connects with "Allow Access" set to "Anyone on the Same Network" in the AirPlay
  settings.
- `AppleTv::open_url`.
- `mrp::Client::set_output_volume`.
- `AppleTv::set_rating`: no app on the test devices sent a rating range.
- `toggle_captions` on a device with a source version before "600.20". The source version is
  the value `_sv` that the TV gives in its answer to `_systemInfo` at connect, and "600.20" is
  the first one with the request `ToggleCaptions`. An older device gets the Companion media
  control command with number 13, as from the iPhone remote. No test device has such a version.
  tvOS 27.3 answers command 13 and does nothing.
- `volume` and `set_volume` over Companion: in the status form they were tested only by a read of
  the value after a set. The output was a receiver with relative volume only, where the sound
  volume does not change in either form. The forms are in
  [protocol-notes.md](protocol-notes.md#companion-media-control).
- Siri over MRP: whether the connection must stay open after `finish`, as it must over Companion.

## Notes about the Apple TV

### Captions

- `toggle_captions` fails with `Error::CaptionsUnknown` while the TV reports no caption state.
- A second call before the next now playing event changes nothing. tvOS 27.3 follows the state
  in the request.
- On the Home Screen, tvOS 27.3 answers and does nothing.

### Now playing after Home with a paused item

Seen on tvOS 27.3, build 24K330.

- Music and the Apple TV app keep the item. `refresh` keeps it, and `play` on the Home Screen
  plays it again.
- After Home, an app of another company loses the item on a new connection and on `refresh`.
  Tested with a live stream and a recorded program of one app:
  - An open connection keeps the paused item and the TV sends no change.
  - A new connection gets the app with a paused player and no item, also as answer to the item
    request, so its now playing value is empty.
  - `refresh` on the open connection gets the same answer and removes the item.
  - `play` on the Home Screen did not start the item; about 5 s later the TV removed the app from
    now playing.
  - When the app is opened again, the TV sends the item again.
  - `refresh` while the paused app is in front keeps the item.

### Power

- A wake right after a sleep can fail. tvOS 27 ignores a wake that comes
  less than about 5 s after the TV starts to sleep (measured: 4 s fails, 5 s works). `turn_on`
  waits until 6 s after the start of the sleep when it knows when the sleep started.
- The power state is `Awake` about 5 s after the wake.
- `turn_on` presses Wake again every 10 s while the power state still reads asleep, at most
  3 times. It does not wait for these presses. The reason: tvOS 27.3 sometimes ignores a later
  wake too. After a sleep that came right after a wake, the TV stayed asleep in one of two
  tries, and a second Wake key 37 s later woke it. In 4 more tries of that case the first Wake
  was ignored each time and an extra Wake woke the TV.
- Wake keys while the TV wakes or is awake had no effect.
- `turn_on` and `turn_off` are the calls that track the power state. `Key::Power` (Companion
  code 19) does not: on tvOS 27.3 a press opened Control Center, a hold of 2 s put the TV to
  sleep, and a press while asleep woke it. The reported power state did not show that wake.

### Siri

- Siri over MRP does not answer on tvOS 27.2 and 27.2.1: they drop the audio. tvOS 26.6.1 and
  27.3 answer.
- Over Companion, keep the connection open until Siri has answered, for example for 20 s after
  `finish`. On tvOS 27.2.1, when the connection closed a few seconds after `finish`, Siri did not
  answer. Over MRP this was not tested.
- Over Companion, call `finish` before the TV stops listening (see `Event::SiriEndpoint`). On
  tvOS 27.2.1, when the TV stopped listening before `finish`, the dimmed Siri layer could stay on
  the screen after the answer, and no remote could navigate in the app for some minutes. Control
  Center still worked. Apple's Siri Remote does the same when it is held too long. Pressing Siri
  and then Back (`Key::Menu`) twice removed the Siri layer.
- tvOS 27.3 also sends `Event::SiriEndpoint` right after a normal release. So an event that comes
  before the first audio of a hold is most likely from the hold that came before it.
- The TV stops listening after about 5 s of silence. This was seen on the screen on tvOS
  27.3.1; it was not measured.

### Keys

- `Key::TopMenu`: some apps go to the Home Screen, some do nothing.
- `Key::PageUp` and `Key::PageDown` (Companion codes 15 and 16): on tvOS 27.3 they showed nothing
  while a video played, and nothing in a list.
- `Key::Mute` (Companion code 18): on tvOS 27.3 the first press muted the content and the second
  press ended the mute. The MRP button `Mute` did the same.
- `AppleTv::play_pause` in the screensaver only wakes the TV while the TV app plays an
  advertisement before a show. The TV sends no now playing data then, so the call does not
  resume playback.

### MRP touch

- tvOS 26.6.1, 27.2.1 and 27.3 did not accept MRP touch, so ratv does not have it. Touch uses
  Companion. The results and the code to test again are in
  [mrp-virtual-touch.md](mrp-virtual-touch.md).

### Volume and mute

- `set_muted` can return `Ok` and not mute. This was seen on tvOS 27.3 with a receiver that the
  Apple TV controls over HDMI-CEC. `Key::Mute` muted the receiver there.
- With a receiver that the Apple TV controls over HDMI-CEC, the TV does not report the mute
  state (tvOS 27.3.1).
- The other volume control modes of tvOS (receiver or TV via IR, a learned IR device, speakers
  over the network such as HomePod) were not tested.

### Apps and accounts

- `launch_app` gives no error for an app that the TV does not have, and nothing opens (tvOS
  27.3). Check the bundle id with `apps` first.
- `switch_account`: on tvOS 26.6.1 it switched one time, but switching back to the first account
  failed.
- The TV does not report the app in front. `NowPlaying::app` is the app that plays media.
- The TV does not report the current account. `accounts` gives the list only.

### Text input

- `text` and `text_field` give the text that the TV reports, and it can be old. On tvOS 27.3, the
  Search screen of the TV app sometimes reported old text right after the screen was opened,
  while the screen showed other text. `set_text` and `clear_text` still gave the right text on
  the screen.
- `delete_text` can remove only a part of an emoji or of a combined character (for example a
  letter with an accent mark). `text` then differs from the field. This was seen in the password
  dialog of Settings on tvOS 27.3. Plain letters and digits are not affected.

## Notes about apps

Apps decide how they handle commands. Check `NowPlaying::supports` before you show a control.
Right after the MRP connect, call `AppleTv::wait_for_state` first. It waits until the app's
command list arrives, at most until `ClientOptions::state_wait` after the connect. For chapter
controls, use `NowPlaying::can_next_chapter` and `can_previous_chapter`: the calls also seek to a
chapter start when the app does not list the command.

### Fast forward and rewind

- For apps in `ClientOptions::skip_only_apps`, `AppleTv` skips forward
  and back when the app lists skip. The reason: Disney+ lists fast forward and rewind, but does
  not stop when asked. It continues, or goes back to the start position. HBO Max and Netflix do
  not list them. Skip works in all three. This was seen on tvOS 26.6.1 and
  27.2.1.

### Skip while paused

- `AppleTv::skip` seeks while paused, except for apps in `skip_only_apps`.
  The reason: the Apple TV app drops skips after a pause. `ClientOptions::seek_skips_while_paused`
  turns this off. The app can start playback after a skip or seek while paused.

### Play/pause while nothing plays

- The MRP command does not go to the app on the screen. It can
  start a song of the Music app behind another app, or do nothing. With
  `ClientOptions::play_pause_key_when_nothing_plays` (off by default), `AppleTv::play_pause`
  presses the `PlayPause` key then, which goes to the app on the screen. On the Home Screen,
  while no app holds an item, the key does nothing.

### Playback speed

- `set_playback_rate` sends only rates that the app lists. It also sends 1.0 when
  the app lists another normal speed. `NowPlaying::accepts_rate` checks this. Other rates fail
  with `Error::NotListed`. The reason: some apps list `ChangePlaybackRate` without any rates, or
  with fast forward and rewind rates only. Apple Podcasts then skips to the next episode, and the
  Apple TV app changes its fast forward speed. The Apple TV app was seen on tvOS 26.6.1 and
  27.2.1. Show speeds from `NowPlaying::playback_speeds`, and only when it is not empty and
  `NowPlaying::supports` is true for `ChangePlaybackRate`.

### Shuffle and repeat

- `AppleTv` fails with `Error::NotListed` when the app sends a command list
  without the command. Without a command list, they are sent.

### Apple Music songs

`play_apple_music_songs` sets the queue of the Music app and moves to the start song in steps
of at most 50 songs, 300 ms apart. It sends a refused move again. The reasons are below. All of
it was seen on an Apple TV 4K (AppleTV18,1) with tvOS 27.3.1. The facts about single moves
come from a test tool that sent the messages of the call; the call itself then played the right
song in each of 28 runs.

- The Music app stays in the background. An app that plays is paused and stays on the screen.
- A list with one song id that the device does not know fails with handler status 2. The Music
  app then stops and its old queue is gone. A list with a known id and then an unknown one gave
  no error, and the known song played.
- Lists of 1 to 500 songs worked, with and without an album id, also songs of two albums
  without an album id.
- A move (`PlayItemInPlaybackQueue`) counts from the current item. One move of 90 songs worked,
  one of 100 songs was refused.
- Moves with no time between them got answers with no error, but some of them had no effect,
  so the wrong song played. With 300 ms between the moves, each of 14 runs ended on the start
  song.
- A move right after `SetPlaybackQueue` is sometimes refused, mostly while the Music app is
  paused or another app plays. The same move worked when it was sent again.
- A refused move has send error 0 and handler status 0. Only the send error inside the
  `commandResult` field of the answer is set, to 7 (`InvalidOptions`).
- After a start index, "previous" reaches the songs before the start song.
- Calls with one move took 0.3 s to 0.4 s. A call with `start` 499 in a list of 500 songs took
  about 4 s.
- With a user of the TV who has no Apple Music subscription, `SetPlaybackQueue` fails with
  handler status 104 (2 of 2 calls). `PrepareForSetQueue` before it had no error.
- The device does not check the album id. With the id of another album, and with an id that is
  not valid, the songs played from the start song.
- The call works while the Music app does not run, also as the first call after a restart of
  the TV. `SetPlaybackQueue` then took 1.6 s to 1.8 s, and the first move was refused once and
  worked when the call sent it again (2 of 2 calls with a start index). A call with `start` 0
  after the Music app was closed took 0.3 s.

Not tested: other tvOS versions.
