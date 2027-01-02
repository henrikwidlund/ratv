# ratv

Rust library to control Apple TV devices on the local network.

The version is 0.1. The API can change.

What you can do:

- Find devices with mDNS, and pair with the PIN that the TV shows, or with
  the AirPlay password of a TV that requires one.
- Send remote keys and touch swipes.
- Wake the TV, put it to sleep and read the power state.
- List and launch apps, open a URL, list and switch user accounts.
- Read and change the text of the focused text field.
- Control playback, and read now playing and the play queue.
- Play given Apple Music songs in the Music app.
- Read and set volume and mute. List the AirPlay output devices.
- Send Siri voice input.

Contents:

- [Install](#install)
- [Usage](#usage)
  - [Quick start](#quick-start)
  - [Pair](#pair)
  - [Connect](#connect)
  - [AirPlay password](#airplay-password)
  - [Connections](#connections)
  - [Errors](#errors)
  - [Keys, touch and text](#keys-touch-and-text)
  - [Power, apps and accounts](#power-apps-and-accounts)
  - [Playback](#playback)
  - [Now playing](#now-playing)
  - [Volume](#volume)
  - [Siri](#siri)
- [Supported devices](#supported-devices)
- [Apple TV setup](#apple-tv-setup)
- [Protocols](#protocols)
- [Features](#features)
- [Crates](#crates)
- [Examples](#examples)
- [Logging](#logging)
- [Tested devices and known limits](#tested-devices-and-known-limits)
- [Not supported](#not-supported)
- [Networks](#networks)
- [Time limits](#time-limits)
- [Development](#development)
- [Links](#links)
- [Credits](#credits)
- [License](#license)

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

Check [Apple TV setup](#apple-tv-setup) before you pair.

`AppleTv` uses two protocols. Companion is the protocol of the iPhone
remote. MRP is the Media Remote Protocol; it runs over AirPlay 2. See
[Protocols](#protocols) for what each one does.

### Quick start

To try the library, run the examples in a clone of the repository:

```sh
git clone https://github.com/henrikwidlund/ratv
cd ratv
cargo run --example scan                                                 # list devices with their addresses
cargo run --example companion -- 192.0.2.20:49153 pair tv.credentials    # the TV shows a PIN: type it
cargo run --example remote -- tv.credentials play                        # send a command
```

The address for `pair` is the `Companion` line of the TV in the `scan`
output.

In your own code, the steps are:

1. Find the TV with `scan` and make `Endpoints` from the device, see
   [Connect](#connect).
2. Pair one time and save the credentials, see [Pair](#pair).
3. Connect with `AppleTv::connect` and the saved credentials, see
   [Connect](#connect).

### Pair

Pair one time with the PIN that the TV shows. Save the credentials.
`pair` uses Companion when `endpoints` has a Companion address, else
AirPlay. Credentials from Companion pairing
work for Companion and MRP on the tested tvOS versions. They contain a
secret key, so make sure that only the owner can read the file. Get
`endpoints` from `scan`, as in [Connect](#connect).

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
        // The TV shows the PIN now. Ask the user for it.
        let mut pin = String::new();
        std::io::stdin().read_line(&mut pin)?;
        // A prompt can take one PIN only. Check the PIN before `finish`.
        if !ratv::is_valid_pin(pin.trim()) {
            return Err("not a PIN".into());
        }
        let credentials = prompt.finish(pin.trim()).await?;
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

Two settings of the TV change pairing. Read both from the device of the
scan before you call `pair`:

- `Device::airplay_password_required` is `Some(true)`: the TV shows no PIN.
  Pair with the password, see [AirPlay password](#airplay-password).
- `Device::pairing_disabled` is `Some(true)`: `pair` fails. See "Allow
  Access" in [Apple TV setup](#apple-tv-setup).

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

`AppleTv::connect` succeeds when at least one protocol connects. Then
`AppleTv::is_open` tells whether a protocol is open, and
`AppleTv::connect_error` gives the error of a protocol that did not
connect. A call that needs that protocol fails with `Error::NotConnected`.
`connect_missing` adds the protocol later, see [Connections](#connections).

### AirPlay password

When "Require Password" is on in the AirPlay settings of the TV:

- Pairing needs the password. The TV shows no PIN.
- MRP needs the password at each connect. Companion connects without it.

`Device::airplay_password_required` of the device from the scan is
`Some(true)` then. The value is from the scan and can be old, so the error
of the connect decides.

`pair` returns the same prompt with and without a password, so it does not
tell which secret the TV expects. Read `airplay_password_required` before
you ask the user. Then finish with `finish_with_password`:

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

At connect, set the password in `ClientOptions::airplay_password`. Without
it, `AppleTv::connect` gives a handle with Companion only. Ask the user for
the password, then connect MRP:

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

- Wrong password: `Error::is_password_rejected` is true for the error.
  Keep the old handle then: Companion still works on it. When `connect_missing`
  also connected Companion again, it gives a new handle; read its
  `connect_error(Protocol::Mrp)` for the password error.
- Locked check: the TV locks the password check after several connects
  with a wrong password. A connect with a password then fails with an
  error for which `Error::is_password_locked` is true. Do not connect
  again at once then. How long the lock lasts is not known. The
  [device notes][device-notes] have the test result.
- No password: set the option to `None` when the user gave no password.
- Empty password: every connect call fails with
  `Error::InvalidArgument(Argument::Password)` and sends nothing.
  `finish_with_password` fails with the same error, and the prompt cannot
  be used again.
- The library never logs the password and does not store it. An MRP
  connection that answered the password challenge keeps a hash of the
  password in memory until the connection ends.

### Connections

- The TV closes an open Companion connection when a new one connects with
  the same credentials. Share one client with `clone()` instead of
  connecting again. `AppleTv` and the clients are fast to clone.
- `AppleTv::refresh` asks the TV again for now playing and, over
  Companion, the media control flags. Use it to check that the connections
  still work, for example after the host was asleep: it fails when a
  protocol does not answer or has closed. If
  `companion::Client::refresh_checks_connection` is false, `refresh` does
  not check the Companion connection.
- `media_controls` can be `None` right after the connect. On a TV with the
  legacy form of Companion media control, the first flags can come after
  the connect, as an `Event::MediaControl`. Call `events` first, then read
  `media_controls`. The [protocol notes][protocol-notes] describe the two
  forms.
- Companion closes the connection when
  `ClientOptions::max_silent_timeouts` requests in sequence get no answer
  while the TV sends nothing (default 2, and 0 turns this off). `closed`
  then gives `Error::NoAnswer`.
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

### Errors

`Error` has checks that tell what to do next:

- `Error::is_closed`: the connection is closed. Connect again.
- `Error::is_transient`: the same call can work later, for example after a
  timeout, a closed connection or while the network is down.
- `Error::is_auth`: the TV rejected the credentials, or the PIN or the
  AirPlay password while pairing. After a failed connect, pair again.
- `Error::is_other_device`: another device answered at the address. Scan
  again to find the paired TV.
- `Error::is_refused`: the TV refused the TCP connection. The port can
  have changed, so scan again.
- `Error::is_access_denied`: see "Allow Access" in
  [Apple TV setup](#apple-tv-setup).
- `Error::is_password_required`, `is_password_rejected` and
  `is_password_locked`: see [AirPlay password](#airplay-password).

### Keys, touch and text

- Keys are in `Key`: arrows, select, menu, home, play/pause, volume, mute,
  power, Siri, Guide, page up and down, screensaver and more.
- `press` presses and releases a key. `double_tap` does this two times
  fast. `hold` holds a key for the time you pass.
  `click` sends a key as one message over Companion, and as a press over
  MRP. `key_down` holds a key until its `KeyHold` is released or dropped,
  so key down and key up are separate.
- `app_switcher`, `context_menu` and `control_center` open those screens.
- `guide_supported` tells whether the Guide key does something on the
  current screen.
- Touch: `swipe` swipes between two points, and `swipe_direction` swipes
  by direction. `tap` presses Select.
- Text input: read the whole focused text field (text before and after
  the cursor, title, secure flag), set, append, delete and clear its text,
  and follow changes with events.

### Power, apps and accounts

- Power: `turn_on`, `turn_off` and the power state.
- Apps: list installed apps, read the icon, the type and the genre of each
  app, launch an app, open a URL.
- User accounts: list them and switch.

### Playback

- Calls: play, pause, play/pause, stop, next, previous, seek, skip, fast
  forward, rewind, playback speed, shuffle, repeat, chapters, audio and
  subtitle languages, rating, like and dislike. `play_pause` over
  Companion also wakes the TV from the screensaver.
- `toggle_captions` turns captions on or off, as the captions button of
  the iPhone remote does. It fails with `Error::CaptionsUnknown` while the TV
  reports no caption state.
- `media_controls` tells which media controls the now playing app
  supports.
- `NowPlaying::up_next` is the play queue of the player.
  `play_queue_item` plays an item from it.
- `play_apple_music_songs` replaces the queue of the Music app with songs
  of the Apple Music catalog and plays one of them. `mrp::AppleMusicSongs`
  holds the song ids (at most 500), the album id if all songs are from one
  album, and the index of the song to start with. The ids are the numbers
  in `music.apple.com` links and in the answers of the iTunes lookup.
  - The Music app plays in the background. Launch `com.apple.TVMusic` to
    show it.
  - A start index above 0 takes more steps: the call moves to the song in
    steps of at most 50 songs, 300 ms apart.
  - When a step fails, the later steps are not sent and the queue is not
    set back. A list with one song id that the TV does not know fails
    with `Error::CommandFailed` with `handler_status` 2, and the old queue
    of the Music app is gone. The rustdoc of the call has the state of the TV
    after each failure.

Apps decide which commands they support:

- Check `NowPlaying::supports` before you show a control. Right after the
  MRP connect, call `AppleTv::wait_for_state` first. It waits until the
  app's command list arrives, at most until `ClientOptions::state_wait`
  (default 1 s) after the connect.
- For chapter controls, use `NowPlaying::can_next_chapter` and
  `can_previous_chapter`.
- Show speeds from `NowPlaying::playback_speeds`, and only when it is not
  empty and `NowPlaying::supports` is true for `ChangePlaybackRate`.
  `set_playback_rate` fails with `Error::NotListed` for a rate that
  `NowPlaying::accepts_rate` does not accept.
- Shuffle and repeat fail with `Error::NotListed` when the app sends a
  command list without the command.
- `ClientOptions::skip_only_apps`, `seek_skips_while_paused` and
  `play_pause_key_when_nothing_plays` change how `AppleTv` handles apps
  that do not follow a command.

The [device notes][device-notes] give the full rules and what each tested
app does (the Apple TV app, Disney+, HBO Max, Netflix, Music, Apple
Podcasts).

### Now playing

`AppleTv::now_playing` gives a `NowPlaying` value: title, artist, album,
genre, age rating, season, episode, state, rate, position, duration,
artwork, captions on or off, and the commands that the app supports.

- The age rating is in `NowPlaying::content_rating`. The episode title is
  in `NowPlaying::subtitle`.
- The Apple TV app sends some fields in a separate archive, not in the
  normal metadata fields. `NowPlaying` reads them too: genre and age
  rating for movies and shows, and season, episode number and episode
  title for shows.
- The value uses the MRP data. When both protocols name the same item,
  Companion gives the state, rate and position if it changed them last
  (about 0.5 s sooner than MRP), and the artwork image and whether
  captions are on.

The value is empty (equal to `NowPlaying::default()`) after Home, when MRP
has no title and Companion says that nothing plays. It stays empty until
one of these happens:

- The app plays (`PlaybackState::Playing` or `Seeking`).
- MRP sends the title of the app.
- Companion reports an item that is not stopped, for example while the app
  starts.

[`docs/ARCHITECTURE.md`](https://github.com/henrikwidlund/ratv/blob/main/docs/ARCHITECTURE.md#now-playing)
has more rules for the empty value.

`AppleTv::now_playing_known` is true when the value holds data from the
TV. Then an empty value means that nothing plays.
`wait_now_playing_known` waits for it, at most for the time you pass.
While MRP is open, the value is known once MRP sent its first value. MRP
sends it when the TV has sent its state after connect, usually well
below 0.1 s after connect, at most about 0.5 s. Until then, the value has
the Companion data, or is empty without Companion.

### Volume

- `AppleTv::volume` gives the volume and mute state. It needs MRP.
- `mrp::Volume::level` is `None` when the TV has no absolute level, for
  example when it controls a receiver over HDMI-CEC (control over the HDMI
  cable).
- `set_volume` and `set_muted` fail with `Error::VolumeNotAvailable` when
  the TV reports that it cannot change the volume.
- `Key::VolumeUp` and `Key::VolumeDown` press the volume keys. They need
  no level.
- `set_muted` can return `Ok` and not mute, see the
  [device notes][device-notes].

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
open. With feature `opus`, send 16-bit, 16 kHz, mono PCM in chunks of any
size with `push_pcm` instead. `Siri` can move to another task.

What to do over Companion:

- Keep the connection open until Siri has answered, for example for 20 s
  after `finish`.
- Call `finish` before the TV stops listening. The Companion event
  `Event::SiriEndpoint` (from `companion::Client::events`) tells when the
  TV stopped listening. If `finish` comes later, the Siri layer can stay
  on the screen. Ignore an event that comes before the first audio of a
  hold: tvOS 27.3 also sends one right after a normal release, see the
  [device notes][device-notes].
- When Companion reported that the TV is asleep, `start_siri` only clicks,
  presses and releases the Siri key, and fails with `Error::SiriAsleep`. It
  does not use MRP then. Wake the TV, wait until `last_power_state` is
  awake, and start again.

The [device notes][device-notes] have the test results for these rules,
and the tvOS versions where Siri over MRP does not answer.

How a Siri session behaves over Companion:

- Dropping `Siri` also releases the key and stops the session. Call
  `finish` to send the rest of the audio and to see errors.
- `start_siri` does not wait for the answer to the session start. If the TV
  refuses the start or does not answer, the next `send`, `push_pcm` or
  `finish` fails with that error, and Siri is still released.
- Each audio event has a level from 0.0 to 1.0. `push_pcm` measures it from
  the samples. For packets from `send`, it is 1.0, or the value of
  `set_gain`.
- A Menu press or click (`Key::Menu`, also from `play_pause` on the
  screensaver) while Siri is held stops the Siri session first.
  `Siri::ended` is then true, later audio is not sent, and `finish` only
  releases the key.
- When the TV stops listening, the session continues: `Siri::ended` stays
  false, later audio is sent, and `finish` releases the key and stops the
  session.

The [protocol notes][protocol-notes] say what ratv sends in a Siri session.

## Supported devices

Apple TV HD and Apple TV 4K. MRP needs tvOS 15 or later. Only two Apple TV
4K models were tested, see
[Tested devices and known limits](#tested-devices-and-known-limits).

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
- "Require Password" in the AirPlay settings of the TV: pairing and MRP
  then need the password. See [AirPlay password](#airplay-password).
- "Allow Access" in the AirPlay settings of the TV must not be "Only People
  Sharing This Home". With that setting:
  - `pair` fails, and the TV shows nothing.
  - MRP does not connect with credentials made earlier. Companion still
    connects with them.
  - `Error::is_access_denied` is true for the error of `pair` and of the
    MRP connect. Tell the user to change the setting.
  - `Device::pairing_disabled` of the device from the scan is `Some(true)`.
    The value is from the scan and can be old, so check the error too.
- The library uses these ports of the TV: Companion on the port of
  `_companion-link._tcp`, AirPlay on the port of `_airplay._tcp` (usually
  7000), and the event and data ports that the TV gives in the AirPlay
  setup. Discovery uses mDNS on UDP port 5353. See [Networks](#networks)
  for other subnets.

## Protocols

`AppleTv` connects with two protocols, Companion and MRP over AirPlay 2.
Each method uses the protocol that supports it:

| Feature                                                                                                               | Protocol                                      |
|-----------------------------------------------------------------------------------------------------------------------|-----------------------------------------------|
| keys                                                                                                                  | Companion, else MRP                           |
| play, pause, play/pause, next, previous, skip, fast forward, rewind                                                   | MRP, else Companion                           |
| seek, stop, shuffle, repeat, speed, rating, like, languages, chapters, queue, Apple Music songs, artwork, volume state, mute | MRP                                           |
| now playing                                                                                                           | MRP, with Companion merged in, else Companion |
| volume                                                                                                                | MRP, else Companion                           |
| power, apps, accounts, text input (read, set, append, delete, clear), swipe, swipe by direction, tap, captions toggle | Companion                                     |
| media control flags, Guide key support                                                                                | Companion                                     |
| output device list (`mrp::Volume::outputs`)                                                                           | MRP                                           |
| Siri                                                                                                                  | Companion, else MRP                           |

How to read "A, else B":

- A is open: the call uses A.
- A is not open and B is open: the call uses B.
- Neither is open: the call fails.

When the app does not list a command over MRP, the calls in the second row
use another way to do the same, for example Companion or a key press.

Some keys work with one protocol only: `Key::TopMenu` needs MRP.
`Key::Guide`, `PageUp`, `PageDown`, `Power` and `Screensaver` need
Companion. `control_center` presses `Key::Power`, so it needs Companion
too.

In a build with one protocol, the client of that protocol
(`ratv::companion::Client` or `ratv::mrp::Client`) has the features of each
row that names the protocol, also of an "A, else B" row.

Now playing differs by protocol. This matters for a build with one
protocol only (see [Features](#features)):

- Companion gives title, state, rate, position, duration, artwork and
  captions on or off.
- MRP gives all fields except the image in `NowPlaying::artwork_data` and
  captions on or off. `artwork` gets the image on request.

Some calls are only on the protocol clients from `AppleTv::companion` and
`AppleTv::mrp`, for example Companion events and changes to the output
devices. `AppleTv::from_clients` makes a handle from clients that were
connected on their own.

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

HAP is the HomeKit Accessory Protocol.

How the crates work together, the background tasks, the connection life
cycle, the now playing merge and the log spans:
[`docs/ARCHITECTURE.md`](https://github.com/henrikwidlund/ratv/blob/main/docs/ARCHITECTURE.md).
Details of the messages that ratv sends: the
[protocol notes][protocol-notes].

## Examples

Run the examples in a clone of the repository. The address for `pair` is
from the `scan` output, see [Quick start](#quick-start).

```sh
cargo run --example scan                                                 # list devices
cargo run --example companion -- 192.0.2.20:49153 pair tv.credentials    # pair, save credentials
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
`Debug` of the clients, `AppleTv`, `Account`, `TextField` and
`ratv_companion::text_input::TextPayload` shows lengths, not the text,
account data or audio, also with `sensitive-logs`.

```sh
RUST_LOG=ratv=debug cargo run --example remote -- tv.credentials play
```

Each connection and pairing has a `session` span with `protocol`, `id` and,
when there is one, `addr`. A filter for only one module, for example
`ratv::mrp=debug`, turns the spans off, so use a filter for `ratv`.
[`docs/ARCHITECTURE.md`](https://github.com/henrikwidlund/ratv/blob/main/docs/ARCHITECTURE.md#log-spans)
has the level and the target of the spans.

## Tested devices and known limits

Tested devices:

- Apple TV 4K (AppleTV6,2) with tvOS 26.6.1.
- Apple TV 4K (AppleTV18,1) with tvOS 27.2.1, 27.3 and 27.3.1.

The [device notes][device-notes] list what was tested on each device, what
was not tested, and how tvOS and apps behave. The limits that users meet
most:

- Siri over MRP does not answer on tvOS 27.2 and 27.2.1. Siri over
  Companion answered on tvOS 27.2.1.
- `turn_on` right after a sleep takes some seconds: tvOS 27 ignores a wake
  that comes less than about 5 s after the TV starts to sleep. `turn_on`
  waits until 6 s after the start of the sleep, when it knows the start.
- On tvOS 27.3, `launch_app` gives no error for an app that the TV does
  not have. Check the bundle id with `apps` first.
- A paused item of an app of another company can be missing after Home on
  a new connection.
- `set_muted` did not mute a receiver that the TV controls over HDMI-CEC.
  `Key::Mute` did.
- `AppleTv::open_url`, `AppleTv::set_rating` and
  `mrp::Client::set_output_volume` were not tested on a device.

## Not supported

The iPhone remote can also do these over Companion. ratv does not do them:

- Up Next in the Apple TV app: read the list, add and remove items, mark
  items as watched. This list is not the play queue in
  `NowPlaying::up_next`.
- Read the Top Shelf items of the app in focus.
- Play a given movie or show.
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
- `ClientOptions::device_id` sets the device id that the TV sees, as a
  `MacAddress`, for example `"AA:BB:CC:DD:EE:FF".parse()?`. By default it is
  made from the credentials.

## Time limits

| Option                           | Default   | Limits                                   |
|----------------------------------|-----------|------------------------------------------|
| `ScanOptions::timeout`           | 3 s       | the whole scan                           |
| `PairOptions::timeout`           | 5 s       | each pairing step and each write         |
| `ClientOptions::timeout`         | 5 s       | each request after connect               |
| `ClientOptions::connect_timeout` | `timeout` | each connect step                        |
| `ClientOptions::stall_timeout`   | not set   | a connect step, before one new try       |
| `ClientOptions::write_timeout`   | 10 s      | each write on an open connection         |
| `ClientOptions::state_wait`      | 1 s       | the wait for the app's command list      |

- `ClientOptions::stall_timeout` starts a connect again, one time, when a
  step gets no answer in that time. It is used only when it is shorter than
  `connect_timeout` (or `timeout`). This helps when packets are lost, for
  example right after the network is ready.
- A time limit of zero in `ClientOptions::timeout`, `connect_timeout`,
  `stall_timeout` or `write_timeout` makes connect fail with
  `Error::InvalidArgument`. A zero `PairOptions::timeout` makes pairing fail
  in the same way.
- `ClientOptions::max_silent_timeouts` closes a Companion connection that
  does not answer, see [Connections](#connections).

## Development

[CONTRIBUTING.md](https://github.com/henrikwidlund/ratv/blob/main/CONTRIBUTING.md)
has the setup, the rules and the checks for a change to the library.

## Links

- [CHANGELOG.md](https://github.com/henrikwidlund/ratv/blob/main/CHANGELOG.md):
  the changes of each release.
- [SECURITY.md](https://github.com/henrikwidlund/ratv/blob/main/SECURITY.md):
  how to report a security problem.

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

[device-notes]: https://github.com/henrikwidlund/ratv/blob/main/docs/device-notes.md
[protocol-notes]: https://github.com/henrikwidlund/ratv/blob/main/docs/protocol-notes.md
