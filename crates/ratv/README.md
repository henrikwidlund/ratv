# ratv

Rust library to control Apple TV devices on the local network.

Contents:

- [What it does](#what-it-does)
- [Supported devices](#supported-devices)
- [Apple TV setup](#apple-tv-setup)
- [Install](#install)
- [Usage](#usage)
  - [Pair](#pair)
  - [Connect](#connect)
  - [Connections](#connections)
  - [Now playing](#now-playing)
  - [Siri](#siri)
- [Features](#features)
- [Crates](#crates)
- [Examples](#examples)
- [Logging](#logging)
- [Tested](#tested), [Not tested](#not-tested),
  [Notes about the Apple TV](#notes-about-the-apple-tv) and
  [Notes about apps](#notes-about-apps)
- [Not supported](#not-supported)
- [Networks](#networks): subnets, IPv6, time limits and the device id
- [Development](#development), [Credits](#credits) and [License](#license)

## What it does

What you can do:

- Discovery with mDNS, and pairing with the PIN that the TV shows, or with
  the AirPlay password of a TV that requires one.
- Remote keys: arrows, select, menu, home, play/pause, volume, mute, power,
  Siri, Guide, page up and down, screensaver and more (see `Key`). Press,
  double tap, hold, and separate key down and up. `click` sends a key as
  one message over Companion, and as a press over MRP. `key_down` holds a
  key until its `KeyHold` is released or dropped. `app_switcher`,
  `context_menu` and `control_center` open those screens.
- Touch: swipe between two points and swipe by direction. `tap` presses Select.
- Power: wake, sleep and the power state.
- Apps: list installed apps, read the icon, the type and the genre of each
  app, launch an app, open a URL.
- User accounts: list them and switch.
- Text input: read the whole focused text field (text before and after
  the cursor, title, secure flag), set, append, delete and clear its text,
  and follow changes with events.
- Playback: play, pause, play/pause (with Companion, wakes the device from
  the screensaver), stop, next, previous, seek, skip, fast forward,
  rewind, playback speed, shuffle, repeat, chapters, audio and subtitle
  languages, rating, like and dislike. `toggle_captions` turns captions on
  or off, as the captions button of the iPhone remote does.
- Now playing: title, artist, album, genre, age rating, season,
  episode, state, rate, position, duration, artwork, subtitles on or off, and the
  commands that the app supports. See [Now playing](#now-playing) for the
  Apple TV app.
- Play queue of the player (`NowPlaying::up_next`), and play an item from
  it.
- Volume and mute, AirPlay output devices.
- Which media controls the now playing app supports, and whether the Guide
  button does something on the current screen.
- Siri voice input.

`AppleTv` connects with two protocols, Companion and MRP over AirPlay 2.
Each method uses the protocol that supports it. "A, else B" means: A is used
when it is open, or when B is also not open. B is used when A is not open
and B is open. When the app does not list a command over
MRP, the calls in the second row use another way to do the same, for example
Companion or a key press.

| Feature                                                                                                               | Protocol                                      |
|-----------------------------------------------------------------------------------------------------------------------|-----------------------------------------------|
| buttons                                                                                                               | Companion, else MRP                           |
| play, pause, play/pause, next, previous, skip, fast forward, rewind                                                   | MRP, else Companion                           |
| seek, stop, shuffle, repeat, speed, rating, like, languages, chapters, queue, artwork, volume state, mute             | MRP                                           |
| now playing                                                                                                           | MRP, with Companion merged in, else Companion |
| volume                                                                                                                | MRP, else Companion                           |
| power, apps, accounts, text input (read, set, append, delete, clear), swipe, swipe by direction, tap, captions toggle | Companion                                     |
| Siri                                                                                                                  | Companion, else MRP                           |

Some keys work with one protocol only: `Key::TopMenu` needs MRP.
`Key::Guide`, `PageUp`, `PageDown`, `Power` and `Screensaver` need
Companion. `control_center` presses `Key::Power`, so it needs Companion
too.

Some calls are only on the protocol clients from `AppleTv::companion` and
`AppleTv::mrp`, for example Companion events and changes to the output
devices. `AppleTv::from_clients` makes a handle from clients that were
connected on their own.

What each protocol gives. This matters for a build with one protocol only
(see [Features](#features)):

- Companion: keys, touch, power, apps, accounts, text input, volume,
  playback commands (play, pause, next, previous, skip, fast forward,
  rewind), now playing (title, state, rate, position, duration, artwork,
  subtitles on or off), which media controls the now playing app supports,
  Guide button support, Siri voice input.
- MRP: keys, now playing (all fields except the image in
  `NowPlaying::artwork_data` and subtitles on or off), the artwork image on
  request (`artwork`), all playback commands (also seek, stop, shuffle,
  repeat, speed, rating, like and dislike), languages, chapters, play queue,
  volume and mute, output devices, Siri voice input.

The version is 0.1. The API can change.

## Supported devices

Apple TV HD and Apple TV 4K. MRP needs tvOS 15 or later. Only two Apple TV
4K models were tested, see [Tested](#tested).

Client platforms: Linux, macOS and Windows on x64 and arm64, including ARM
Linux boards (`aarch64-unknown-linux-gnu`). No C dependencies. CI builds
and tests on Linux and Windows; macOS is not tested in CI.

Minimum supported Rust version: 1.100.

## Apple TV setup

- Siri must be on for Siri voice input (Settings > General > Siri).
- The TV lists each pairing in Settings > Remotes and Devices with
  `PairOptions::name` (default: `ratv`). Give each app its own name. When an
  entry is removed there, its credentials stop working. When several entries
  have the same name, removing one can remove the others too.
- When "Require Password" is on in the AirPlay settings of the TV, MRP
  needs that password in `ClientOptions::airplay_password`. Companion works
  without it. See [Connect](#connect). Pairing needs the password too: the
  TV shows no PIN then. See [Pair](#pair).
- "Allow Access" in the AirPlay settings of the TV must not be "Only People
  Sharing This Home". With it, pairing fails, and MRP does not connect with
  credentials from before. Companion still connects with them.
  `Device::pairing_disabled` of a scan is `Some(true)` then, and
  `Error::is_access_denied` is true for these errors.
- The library uses these ports of the TV: Companion on the port of
  `_companion-link._tcp`, AirPlay on the port of `_airplay._tcp` (usually
  7000), and the event and data ports that the TV gives in the AirPlay
  setup. Discovery uses mDNS on UDP port 5353. See [Networks](#networks)
  for other subnets.

## Install

The crates are not on crates.io yet. Use the repository:

```toml
[dependencies]
ratv = { git = "https://github.com/henrikwidlund/ratv" }
tokio = { version = "1", features = ["macros", "rt"] }
```

With these tokio features, use `#[tokio::main(flavor = "current_thread")]`
on `main`. The default `#[tokio::main]` needs the tokio feature
`rt-multi-thread`.

`cargo doc -p ratv --open` shows the full API.

## Usage

### Pair

Pair one time with the PIN that the TV shows. Save the credentials.
`pair` uses Companion when `endpoints` has a Companion address, else
AirPlay. Credentials from Companion pairing
work for Companion and MRP on recent tvOS versions. They contain a secret
key, so make sure that only the owner can read the file. Get `endpoints`
from `scan`, as in [Connect](#connect).

```rust
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

use ratv::{Endpoints, ExposeSecret, PairOptions};

async fn pair(endpoints: &Endpoints) -> Result<(), Box<dyn std::error::Error>> {
    // Create the file before pairing: the TV keeps a pairing that is not saved.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600); // only the owner can read and write
    let mut file = options.open("tv.credentials")?;
    let result = async {
        let prompt = ratv::pair(endpoints, &PairOptions::default()).await?;
        // `ratv::is_valid_pin` checks a PIN first: `finish` uses up the prompt.
        let credentials = prompt.finish("1234").await?;
        file.write_all(credentials.to_secret_string().expose_secret().as_bytes())?;
        Ok(())
    }
    .await;
    if result.is_err() {
        // This call created the file, so no older file is removed.
        let _ = std::fs::remove_file("tv.credentials");
    }
    result
}
```

If pairing or the write fails, the sample removes the new file. On Windows
the file gets the permissions of its folder. Use a folder in the user
profile.

When "Require Password" is on in the AirPlay settings of the TV, the TV
shows no PIN. The secret of the pairing is then the AirPlay password. Ask
the user for it and finish with `finish_with_password`:

```rust
use ratv::{Credentials, Endpoints, Error, PairOptions, SecretString};

async fn pair_with_password(
    endpoints: &Endpoints,
    password: String,
) -> Result<Credentials, Error> {
    let prompt = ratv::pair(endpoints, &PairOptions::default()).await?;
    prompt
        .finish_with_password(&SecretString::from(password))
        .await
}
```

`pair` returns the same prompt in both cases, so it does not tell which
secret the TV expects. Read `Device::airplay_password_required` of the
device from the scan before you ask the user: `Some(true)` means the
password. An empty password fails with
`Error::InvalidArgument(Argument::Password)` and uses up the prompt.

Read `Device::pairing_disabled` too. `Some(true)` means that "Allow Access"
in the AirPlay settings of the TV is "Only People Sharing This Home". `pair`
fails then, and the TV shows nothing. `Error::is_access_denied` is true for
the error of `pair`, and for the error of an MRP connect with credentials
from before. Tell the user to change the setting. The value is from the scan
and can be old, so check the error too.

### Connect

Find the device and connect:

```rust
use ratv::discovery::{ScanOptions, scan};
use ratv::{AppleTv, ClientOptions, Credentials, Endpoints, ExposeSecret, Key, SecretString};

async fn control() -> Result<(), Box<dyn std::error::Error>> {
    let devices = scan(&ScanOptions::default()).await?;
    let device = devices
        .iter()
        .find(|d| d.is_apple_tv())
        .ok_or("no Apple TV found")?;
    let text = SecretString::from(std::fs::read_to_string("tv.credentials")?);
    let credentials: Credentials = text.expose_secret().parse()?;
    let endpoints = Endpoints::from(device);
    let tv = AppleTv::connect(&endpoints, &credentials, &ClientOptions::default()).await?;

    tv.press(Key::Select).await?;
    tv.pause().await?;
    tv.launch_app("com.netflix.Netflix").await?;
    let mut np = tv.now_playing();
    np.changed().await?; // waits until the next change
    println!("{:?}", np.borrow().title);
    // Returns when one connection closes. See "Connections".
    let reason = tv.closed().await;
    println!("closed: {reason:?}");
    tv.close().await?;
    Ok(())
}
```

When the TV asks for the AirPlay password, `AppleTv::connect` gives a handle
with Companion only. Ask the user for the password, then connect MRP:

```rust
use ratv::{AppleTv, ClientOptions, Credentials, Endpoints, Error, Protocol, SecretString};

/// Returns the new handle with MRP, or `None` if MRP needs no password.
async fn connect_mrp(
    tv: &AppleTv,
    endpoints: &Endpoints,
    credentials: &Credentials,
    mut options: ClientOptions,
    password: String,
) -> Result<Option<AppleTv>, Error> {
    let error = tv.connect_error(Protocol::Mrp);
    if !error.is_some_and(Error::is_password_required) {
        return Ok(None);
    }
    options.airplay_password = Some(SecretString::from(password));
    tv.connect_missing(endpoints, credentials, &options).await
}
```

A wrong password gives an error for which `Error::is_password_rejected` is
true. Keep the old handle then: Companion still works on it. When
`connect_missing` also connected Companion again, it gives a new handle;
read its `connect_error(Protocol::Mrp)` for the password error. The library
never logs the password and does not store it. An MRP connection that
answered the password challenge keeps a hash of the password in memory
until the connection ends.

Set the option to `None` when the user gave no password. With an empty
password, every connect call fails with
`Error::InvalidArgument(Argument::Password)` and sends nothing.

After 7 connects in a row with a wrong password, the TV locked the check:
the next connect with a password failed with an error for which
`Error::is_password_locked` is true. Do not connect again at once then. How
long the lock lasts is not known. In one test it was gone about 12 minutes
later, after "Require Password" was turned off and on.

To know before the connect that the TV asks for a password, read
`Device::airplay_password_required` of the device from the scan. `Some(true)`
means that "Require Password" is on in the AirPlay settings of the TV. The
value is from the scan and can be old, so the error of the connect decides.

### Connections

- The TV closes an open Companion connection when a new one connects with
  the same credentials. Share one client with `clone()` instead of
  connecting again. `AppleTv` and the clients are fast to clone.
- When a call fails with an error where `Error::is_closed` is true, the
  connection is closed; connect again.
- `Error::is_transient` is true when the same call can work later, for
  example after a timeout, a closed connection or while the network is down.
- `AppleTv::refresh` asks the device again for now playing and, over
  Companion, the media control flags. Use it to check that the connections
  still work, for example after the host was asleep: it fails when a
  protocol does not answer or has closed. If
  `companion::Client::refresh_checks_connection` is false, `refresh` does
  not check the Companion connection.
- Companion media control has two forms. The status form
  (`FetchMediaControlStatus`, `MediaControlStatus`, `MediaControlCommand`)
  is used when the device answers `FetchMediaControlStatus` without an
  error during connect. Else the legacy form (`_mcc`, `_iMC`) is used. The
  form is set at connect and does not change while the connection is open.
  `refresh` asks for the flags in the form in use and does not wait for
  them. `volume` and `set_volume` were tested in the status form only by
  a read of the value after a set: the output was a receiver with
  relative volume only, where the sound volume does not change in either
  form.
- On a device that uses the legacy form, the first media control flags can
  come after the connect, as an `Event::MediaControl`. So `media_controls`
  can be `None` right after the connect: call `events` first, then read
  `media_controls`.
- `AppleTv::closed` returns when one of its connections closes, and at once
  if one is already closed. `AppleTv::closed_protocol` waits only on open
  connections and says which one closed. It returns `None` at once if none
  is open.
- After `closed` or `closed_protocol` returns, close all and connect again, or call
  `connect_missing`. `connect_missing` returns a new handle: use it in place
  of the old one, and do not call `close` on the old one. It also adds a
  protocol that did not connect (`Error::NotConnected`). If
  `connect_missing` fails, wait before the next try, because `closed`
  returns at once.
- Dropping the last clone closes the connections in the background, within
  1 s, while the runtime runs. Clones of the clients from `companion()` and
  `mrp()`, handles from `connect_missing`, a `Siri` and a `KeyHold` keep the
  connection of their protocol open too. Call `close` to wait for the close,
  for example at the end of `main`.

### Now playing

`AppleTv::now_playing` uses the MRP data. When both protocols name the same
item, Companion gives the state, rate and position if it changed them last
(about 0.5 s sooner than MRP), and the artwork image and whether subtitles
are on.
After Home, when MRP has no title and Companion says that nothing plays,
the value is empty (equal to `NowPlaying::default()`). An app that MRP
names after the last change of the Companion state or title is shown when
it plays (`PlaybackState::Playing` or `Seeking`). A change of only the
Companion rate, or of only the MRP state, does not count. When the handle
is made while Companion is known and empty, the first app that MRP names
within 2 s does not count either. The value stays empty until the app
plays, MRP sends its title, or Companion reports an item that is not
stopped, for example while the app starts. If the app stops playing before
MRP sends its title, the value is empty again.

`AppleTv::now_playing_known` is true when the value holds data from the
device. Then an empty value means that nothing plays.
`wait_now_playing_known` waits for it, at most for the time you pass.
While MRP is open, the value is known once MRP sent its first value. MRP
sends it when the device has sent its state after connect, usually well
below 0.1 s after connect, at most about 0.5 s. Until then, the value has
the Companion data, or is empty without Companion.

The Apple TV app sends some fields in a separate archive, not in the normal
metadata fields. `NowPlaying` reads them too: genre and age rating for
movies and shows, and season, episode number and episode title for shows.

Apps decide which commands they support, see
[Notes about apps](#notes-about-apps).

### Siri

Siri must be on, see [Apple TV setup](#apple-tv-setup). Audio is Opus,
16 kHz, mono, 20 ms per packet:

```rust
async fn ask_siri(tv: &ratv::AppleTv, packets: Vec<Vec<u8>>) -> Result<(), ratv::Error> {
    let mut siri = tv.start_siri().await?; // holds the Siri key
    for packet in packets {
        siri.send(&packet).await?;         // one packet every 20 ms (wait not shown)
    }
    siri.finish().await                    // the TV then answers
}
```

Siri uses Companion, as the iPhone remote does, and MRP if Companion is not
open (see [Notes about the Apple TV](#notes-about-the-apple-tv)). With
feature `opus`, send 16-bit, 16 kHz, mono PCM in chunks of any size with
`push_pcm` instead. `Siri` can move to another task.

Over Companion, ratv sends what the iPhone remote sends:

- `start_siri` clicks and presses the Siri key and starts the Siri session.
  `finish` and the drop of `Siri` release the key and stop the session.
- `start_siri` does not wait for the answer to the session start. If the TV
  refuses the start or does not answer, the next `send`, `push_pcm` or
  `finish` fails with that error, and Siri is still released.
- Each audio event has a level from 0.0 to 1.0. `push_pcm` measures it from
  the samples. For packets from `send`, it is 1.0, or the value of
  `set_gain`.
- When Companion reported that the TV is asleep, `start_siri` only clicks,
  presses and releases the Siri key, and fails with `Error::SiriAsleep`. It
  does not use MRP then. Wake the TV, wait until `last_power_state` is
  awake, and start again.
- A Menu press or click (`Key::Menu`, also from `play_pause` on the
  screensaver) while Siri is held stops the Siri session first.
  `Siri::ended` is then true, later audio is not sent, and `finish` only
  releases the key.
- When the TV stops listening, it sends a request that the iPhone remote
  does not handle. ratv answers it with the error of a request without a
  handler, as tvOS gives it, and the session goes on: `Siri::ended` stays
  false, later audio is sent, and `finish` releases the key and stops the
  session. The Companion event `Event::SiriEndpoint` (from
  `companion::Client::events`) tells when the TV stopped listening. tvOS 27.3
  also sends it right after a normal release, so one that comes before the
  first audio of a hold is most likely from the hold before.

Over Companion, keep the connection open until Siri has answered, for example
for 20 s after `finish`. On tvOS 27.2.1, when the connection closed a few
seconds after `finish`, Siri did not answer. Over MRP this was not tested.

Over Companion on tvOS 27.2.1, when the TV stopped listening before
`finish` (see `Event::SiriEndpoint`), the dimmed Siri layer could stay on the
screen after the answer, and no remote could navigate in the app for some
minutes. Control Center still worked. Apple's Siri Remote does the same when
it is held too long. To avoid it, call `finish` before the TV stops listening.
Pressing Siri and then Back (`Key::Menu`) twice removed the Siri layer.

## Features

| Feature          | Default | Content                                                      |
|------------------|---------|--------------------------------------------------------------|
| `companion`      | yes     | Companion protocol                                           |
| `mrp`            | yes     | MRP over AirPlay 2                                           |
| `discovery`      | yes     | mDNS scan                                                    |
| `opus`           | no      | Siri input as PCM (turns on `mrp`)                           |
| `sensitive-logs` | no      | Full messages in logs. They can contain personal data.       |

Cargo turns a feature on for the whole build. So any crate in your build
that turns on `sensitive-logs` turns it on for you too. The same holds for
the `accessory` feature of `ratv-hap` (the device side of pairing, for tests).

`AppleTv`, `pair`, `Endpoints`, `Key`, `KeyHold`, `PinPrompt`, `Protocol`
and `Siri` need `companion` and `mrp`.
With one protocol, use `ratv::companion` or `ratv::mrp` directly (`pair`,
`Client::connect`). Small build for ARM boards, with Companion only and no
mDNS scan:

```sh
cargo build -p ratv --no-default-features --features companion --profile embedded --target aarch64-unknown-linux-gnu
```

The `embedded` profile is defined in this repository's `Cargo.toml`. To use
it in your own project, copy `[profile.embedded]` to your `Cargo.toml`.

## Crates

| Crate            | Content                                        |
|------------------|------------------------------------------------|
| `ratv`           | Public API, tokio                              |
| `ratv-codec`     | TLV8, OPACK, binary plist, Apple time          |
| `ratv-hap`       | HAP pairing and encryption                     |
| `ratv-companion` | Companion frames and messages                  |
| `ratv-airplay`   | AirPlay 2 RTSP, encrypted channel, data stream |
| `ratv-mrp`       | MRP messages and player state                  |
| `ratv-discovery` | mDNS queries and TXT records                   |

How the crates work together, the background tasks, the connection life
cycle, the now playing merge and the log spans:
[`docs/ARCHITECTURE.md`](https://github.com/henrikwidlund/ratv/blob/main/docs/ARCHITECTURE.md).

## Examples

```sh
cargo run --example scan                                                 # list devices
cargo run --example companion -- 192.168.1.20:49153 pair tv.credentials  # pair, save credentials
cargo run --example remote -- tv.credentials play                        # send a command to the first Apple TV
cargo run --example remote -- tv.credentials watch                       # print now playing changes
```

Each example file in
[`crates/ratv/examples`](https://github.com/henrikwidlund/ratv/tree/main/crates/ratv/examples)
shows at the top how to run it, and the commands it takes.

## Logging

The library logs with [`tracing`](https://docs.rs/tracing).

- `warn`: something went wrong, but the library continues, for example when
  frames other than `NO_OP` were skipped while waiting for a pairing reply.
- `debug`: connect, disconnect, handshake and pairing steps, failed or timed
  out requests, invalid or ignored messages, the end of a scan, Siri steps.
- `trace`: each message sent and received, with its kind or id. Received
  Companion messages also have the size.

Errors are returned. Some are also logged at `debug`, for example a failed
connect step.

Credentials, keys, PINs, text, account data and audio are not logged. Feature
`sensitive-logs` adds full messages at `trace`, and the fields of MRP
messages sent and received during Siri at `debug`.
`Debug` of the clients, `AppleTv`, `Account`, `TextField` and `TextPayload`
shows lengths, not the text, account data or audio, also with
`sensitive-logs`.

```sh
RUST_LOG=ratv=debug cargo run --example remote -- tv.credentials play
```

Each connection and pairing has a `session` span with `protocol`, `id` and,
when there is one, `addr`. `AppleTv::connect` and `connect_missing` add a
parent `session` span with `protocol="apple tv"` and no `addr`. The spans
have level `error`, so they are on at every log level except `off`. Their
target is `ratv::log`.
A filter for only one module, for example `ratv::mrp=debug`, turns the
spans off, so use a filter for `ratv`. With the `log` feature of `tracing`
and no `tracing` subscriber, each new span is a `log` record at level
`error`. With span events on, for example `FmtSpan::NEW`, these events have
level `ERROR`. See
[`docs/ARCHITECTURE.md`](https://github.com/henrikwidlund/ratv/blob/main/docs/ARCHITECTURE.md#log-spans).

## Tested

- Apple TV 4K (AppleTV6,2) with tvOS 26.6.1: all commands of the `remote`
  example, except `power` and `rate=<rating>`.
- Apple TV 4K (AppleTV18,1) with tvOS 27.2.1: now playing, playback
  speed, fast forward and rewind, power, Guide, Siri over Companion, the play
  queue, separate key down and up, IPv6 for both protocols, and
  `AppleTv::play_pause` in the screensaver (TV app, Disney+, HBO Max and
  Music).
- Apple TV 4K (AppleTV18,1) with tvOS 27.3: Siri over Companion (without
  `ptt_flags`) and over MRP. The arrows and Select with `press`, 20 times
  each, with no lost key. `click` of Select, Home, the left arrow and
  PlayPause over Companion, and of `Key::TopMenu` over MRP. `Key::Mute`
  over Companion and over MRP. `control_center`. MRP with the messages of
  the media remote service of iOS: connect, now playing and the commands
  in the TV app, Music and HBO Max, a paused app in the background, Siri
  with `send` and with `push_pcm`, close and connect again.
  `toggle_captions` with the request `ToggleCaptions` in the TV app and
  HBO Max.
- Apple TV 4K (AppleTV18,1) with tvOS 27.3.1: MRP with "Require Password"
  on in the AirPlay settings. No password and a wrong password give their
  errors. With the right password in `ClientOptions::airplay_password`, MRP
  connects, stays open for 60 s and closes.
- Apple TV 4K (AppleTV18,1) with tvOS 27.3.1: with "Require Password" on,
  the TV shows no PIN.
  Pairing with `finish_with_password` over Companion and over AirPlay.
  Companion and MRP connect with the credentials of the Companion pairing,
  MRP with those of the AirPlay pairing. After 7 connects in a row with a
  wrong password, the next connect with a password got status 453.
- Apple TV 4K (AppleTV18,1) with tvOS 27.3.1: the TXT values that
  `Device::pairing_disabled` reads, for each "Allow Access" setting. With
  "Only People Sharing This Home": the start of a pairing failed over
  Companion and over AirPlay, and the TV showed nothing. With credentials
  from before, Companion connected and MRP did not. With "Everyone" set
  again, both connected. `Error::is_access_denied` was true for the
  error of the MRP connect and of both pairing starts. After a change of
  the setting, a scan sent 1.5 s later had the new AirPlay `acl` value.
  After the setting was turned off, the Companion `rpFl` value followed
  about 6 s after the change.

## Not tested

- Pairing and connects with "Allow Access" set to "Anyone on the Same
  Network" in the AirPlay settings.
- `AppleTv::open_url`.
- `mrp::Client::set_output_volume`.
- `AppleTv::set_rating`: no app on the test devices sent a rating range.
- `toggle_captions` on a device with a source version before "600.20":
  it gets media control command 13, as from the iPhone remote. No test
  device has such a version. tvOS 27.3 answers command 13 and does nothing.

## Notes about the Apple TV

- Captions: `toggle_captions` fails with `Error::CaptionsUnknown` while
  the device reports no caption state. tvOS 27.3 follows the state in the
  request: a second call before the next now playing event changes nothing.
  On the Home Screen it answers and does nothing.
- Now playing after Home with a paused item (tvOS 27.3, build 24K330):
  - Music and the Apple TV app: the item stays, `refresh` keeps it, and
    `play` on the Home Screen plays it again.
  - An app of another company (tested with a live stream and a recorded
    program of one app): an open connection keeps the paused item and the
    device sends no change. A new connection gets the app with a paused
    player and no item, also as answer to the item request, so its now
    playing value is empty. `refresh` on the open connection gets the same
    answer and removes the item. `play` on the Home Screen did not start
    the item; about 5 s later the device removed the app from now playing.
    When the app is opened again, the device sends the item again.
    `refresh` while the paused app is in front keeps the item.
- Power: tvOS 27 ignores a wake that comes less than about 5 s after the
  device starts to sleep. `turn_on` waits for this when it knows when the
  sleep started. The power state is `Awake` about 5 s after the wake.
  tvOS 27.3 sometimes ignores a later wake too: after a sleep that came
  right after a wake, the device stayed asleep in one of two tries, and a
  second Wake key 37 s later woke it. So `turn_on` presses Wake again
  every 10 s while the power state still reads asleep, at most 3 times,
  and does not wait for this. In 4 more tries of that case the first
  Wake was ignored each time and an extra Wake woke the device. Wake keys
  while the device wakes or is awake had no effect.
- Siri over MRP: tvOS 27.2 and 27.2.1 drop the audio, so Siri does not
  answer. tvOS 26.6.1 and 27.3 answer.
- User accounts: on tvOS 26.6.1, `switch_account` switched one time, but
  switching back to the first account failed.
- Apps: on tvOS 27.3, `launch_app` gives no error for an app that the
  device does not have, and nothing opens. Check the bundle id with `apps`
  first.
- `Key::TopMenu`: some apps go to the Home Screen, some do nothing.
- `Key::PageUp` and `Key::PageDown` (Companion codes 15 and 16): on tvOS
  27.3 they showed nothing while a video played, and nothing in a list.
- `Key::Mute` (Companion code 18): on tvOS 27.3 the first press muted the
  content and the second press ended the mute. The MRP button `Mute` did
  the same.
- `set_muted`: on tvOS 27.3 with a receiver that the Apple TV controls over
  HDMI-CEC, it returned `Ok` and did not mute. `Key::Mute` muted the
  receiver there. The other volume control modes of tvOS (receiver or TV
  via IR, a learned IR device, speakers over the network such as HomePod)
  were not tested.
- `text` and `text_field` give the text that the device reports. On tvOS
  27.3, the Search screen of the TV app sometimes reported old text right
  after the screen was opened, while the screen showed other text.
  `set_text` and `clear_text` still gave the right text on the screen.
- `delete_text`: in the password dialog of Settings on tvOS 27.3, a delete
  of an emoji or of a combined character (for example a letter with an
  accent mark) removed only a part of it. `text` then differs from the
  field. Plain letters and digits are not affected.
- `Key::Power` (Companion code 19): on tvOS 27.3 a press opened Control
  Center, a hold of 2 s put the device to sleep, and a press while asleep
  woke it. The reported power state did not show that wake. `turn_on` and
  `turn_off` are the calls that track the power state.
- `AppleTv::play_pause` in the screensaver: while the TV app plays an
  advertisement before a show, the device sends no now playing data, so
  the call only wakes the device and does not resume playback.
- MRP follows the media remote service of iOS (`mediaremoted`): the
  device info, the updates request, the identifiers of each message, the
  options and the player path of a command, the fields of a queue request
  and the `Disconnected` state at close. The iOS side is known from a read
  of the code of iOS 27.3.1, not from a capture. The differences that stay:
  - Fields that iOS sends and ratv does not: `senderID` of a command, the
    `details` of a volume or mute message, the `label` of a queue request,
    and the visibility field of the client in a player path.
  - The client and the player of a player path are the messages that the
    device sent. ratv merges them: a later message replaces only the
    fields that it carries. A merged message of more than 4096 bytes is
    cut to the bundle id and the display name (client) or to the
    identifier (player).
  - Messages that only ratv sends: the voice input messages of Siri,
    `GET_KEYBOARD_SESSION`, `GET_VOLUME_MUTED`, and `GET_VOLUME` and the
    volume capability query at connect and after a change of the output
    device.
  - Values that rest on an assumed code path of iOS: `sendOptions` 0, the
    origin identifier of a device that is not a companion (four random
    characters), and a queue request without a caching policy.

## Notes about apps

Apps decide how they handle commands. Check `NowPlaying::supports` before
you show a control. Right after the MRP connect, call
`AppleTv::wait_for_state` first. It waits until the app's command list
arrives, at most until `ClientOptions::state_wait` after the connect.
For chapter buttons, use `NowPlaying::can_next_chapter` and
`can_previous_chapter`: the calls also seek to a chapter start when the app
does not list the command.

- Fast forward and rewind: Disney+ lists them, but does not stop when
  asked: it continues, or goes back to the start position. So `AppleTv` skips
  forward and back instead when the app lists skip (apps in
  `ClientOptions::skip_only_apps`).
  HBO Max and Netflix do not list them. Skip works in all three.
- Skip while paused: the Apple TV app drops skips after a pause. So
  `AppleTv::skip` seeks while paused, except for apps in `skip_only_apps`.
  `ClientOptions::seek_skips_while_paused` turns this off. The app can start
  playback after a skip or seek while paused.
- Play/pause while nothing plays: the MRP command does not go to the app
  on the screen. It can start a song of the Music app behind another app,
  or do nothing. With `ClientOptions::play_pause_key_when_nothing_plays`
  (off by default), `AppleTv::play_pause` presses the `PlayPause` key then,
  which goes to the app on the screen. On the Home Screen, while no app
  holds an item, the key does nothing.
- Playback speed: some apps list `ChangePlaybackRate` without any rates, or
  with scan rates only. Apple Podcasts then skips to the next episode, and
  the Apple TV app changes its scan speed. So `set_playback_rate` sends only
  rates that the app lists. It also sends 1.0 when the app lists another
  normal speed. `NowPlaying::accepts_rate` checks this. Other rates fail
  with `Error::NotListed`.
  Show speeds from `NowPlaying::playback_speeds`, and only when it is not
  empty and `NowPlaying::supports` is true for `ChangePlaybackRate`.
- Shuffle and repeat: `AppleTv` fails with `Error::NotListed` when the app
  sends a command list without the command. Without a command list, they
  are sent.

## Not supported

The iPhone remote can also do these over Companion. ratv does not do them:

- Up Next in the Apple TV app: read the list, add and remove items, mark
  items as watched. This list is not the play queue in
  `NowPlaying::up_next`.
- Read the Top Shelf items of the app in focus.
- Play a given movie, show or song.
- Game controller input.
- Find My Remote (find the Siri Remote).

## Networks

- Discovery and pairing work when the client and the TV are on different
  subnets or VLANs, if an mDNS reflector forwards the multicast traffic.
- If multicast is blocked, set `ScanOptions::targets` to the TV's address with
  `MDNS_PORT`. The scan then asks the TV directly.
- The default scan uses IPv4. A link-local IPv6 address (`fe80::`) needs the
  scope id of its interface, and the scan learns it only over IPv6: set
  `ScanOptions::bind` to an IPv6 address, for example `[::]:0`, and
  `ScanOptions::targets` to `discovery::MDNS_IPV6` and `MDNS_PORT` with the
  scope id of the interface, or to a link-local IPv6 address of the TV with
  its scope id.
  With `[::]:0`, IPv4 targets can stay in the list, if the system allows IPv4
  on IPv6 sockets.
- `discovery::scan_until` ends the scan when the function you pass returns
  true, for example when the wanted device has answered. With a multicast
  target, `scan` waits for all of `ScanOptions::timeout`. With only direct
  targets, it ends when every target has answered with complete records, or
  at the timeout.
- `ClientOptions::connect_timeout` limits each connect step (default:
  `timeout`), and `timeout` limits each request after connect. Pairing uses
  `PairOptions::timeout`.
- `ClientOptions::stall_timeout` starts a connect again, one time, when a
  step gets no answer in that time. It is used only when it is shorter than
  `connect_timeout` (or `timeout`). This helps when packets are lost, for
  example right after the network is ready.
- `ClientOptions::write_timeout` limits each write on an open connection
  (default 10 s).
- A time limit of zero in `ClientOptions::timeout`, `connect_timeout`,
  `stall_timeout` or `write_timeout` makes connect fail with
  `Error::InvalidArgument`. A zero `PairOptions::timeout` makes pairing fail
  in the same way, and an empty `ClientOptions::airplay_password` makes
  connect fail in the same way.
- `ClientOptions::device_id` sets the device id that the TV sees, as a
  `MacAddress`, for example `"AA:BB:CC:DD:EE:FF".parse()?`. By default it is
  made from the credentials.

## Development

```sh
cargo fmt --all
cargo clippy --workspace --all-targets --all-features
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
cargo deny --locked check
cargo fmt --manifest-path fuzz/Cargo.toml
cargo clippy --manifest-path fuzz/Cargo.toml --all-targets
```

Comments wrap at 100 columns. Stable rustfmt cannot do this, so
`tools/fmt-comments.sh` formats the code and wraps the comments with nightly
rustfmt of a fixed date. CI checks it. The pre-commit hook in `.githooks`
checks it before each commit, once it is turned on with
`git config core.hooksPath .githooks`. Install the toolchain with:

```sh
rustup toolchain install "$(tools/fmt-comments.sh --toolchain)" --profile minimal --component rustfmt
```

[CONTRIBUTING.md](https://github.com/henrikwidlund/ratv/blob/main/CONTRIBUTING.md)
has the full list that CI runs, with the checks for each feature setup.

Fuzz targets:
[`fuzz`](https://github.com/henrikwidlund/ratv/tree/main/fuzz), for example
`cargo +nightly fuzz run opack`.

Run `cargo run -p proto-gen` in the repository root. It creates
`generated.rs` and `payloads.rs` in `crates/ratv-mrp/src` from the `.proto`
files.

## Credits

- [bunatv](https://github.com/JarekToro/bunatv) by Jarek Toro (MIT, see
  [`LICENSE-MIT-bunatv`](https://github.com/henrikwidlund/ratv/blob/main/crates/ratv-mrp/LICENSE-MIT-bunatv)):
  main protocol reference. The `.proto` files in
  [`crates/ratv-mrp/proto`](https://github.com/henrikwidlund/ratv/tree/main/crates/ratv-mrp/proto)
  are from bunatv.
- [pyatv](https://github.com/postlund/pyatv) (MIT): second protocol reference.
- Our own tests on Apple TV devices.

This project is not made or supported by Apple. Apple TV, AirPlay and Siri
are trademarks of Apple Inc.

## License

MIT ([LICENSE-MIT](LICENSE-MIT)) or Apache-2.0
([LICENSE-APACHE](LICENSE-APACHE)). You can choose one.
