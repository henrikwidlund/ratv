# Architecture

This document is for contributors. It tells how the library works inside. The docs for users are
in the [README](../crates/ratv/README.md). What the device does in tests is in
[device-notes.md](device-notes.md), and message details that a user of the API does not need
are in [protocol-notes.md](protocol-notes.md)
([ADR 0051](adr/0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md)).

The diagrams show the main paths only. The code is the reference. The reasons for the decisions
are in the [ADRs](adr/README.md).

Contents:

- [Terms](#terms): the words that this document, the ADRs and the specs use
- [Components](#components): the crates and how a caller uses them
- [Module map](#module-map): which file holds what
- [Tasks](#tasks): which background tasks run
- [Outbox and requests](#outbox-and-requests): how a call sends a message and gets its answer
  - [Outbox limit](#outbox-limit)
  - [Requests that fail](#requests-that-fail)
  - [Requests of the device](#requests-of-the-device)
- [Channels](#channels): how device data reaches the callers
- [Connection](#connection): how a connection is opened, kept and closed
  - [Connect](#connect)
  - [No answer](#no-answer)
  - [Close](#close)
- [TCP](#tcp): how TCP connects, writes and closes with time limits
- [Limits](#limits): the bounds of each queue, buffer and frame
- [Pairing](#pairing): how pairing runs
- [Text input](#text-input): how the text of the focused text field is kept
- [Playback](#playback): the rules that `AppleTv` adds for apps
- [Siri](#siri): how a Siri hold runs on each protocol
- [Now playing](#now-playing): how the MRP and Companion values are merged
- [Log spans](#log-spans): which spans the logs have
- [Tests and tools](#tests-and-tools): where the tests, fuzz targets and benchmarks are

## Terms

- **Apple TV, the device, the TV**: the Apple TV that the library controls. The three names mean
  the same.
- **Companion**: the protocol of the iPhone remote.
- **MRP**: the Media Remote Protocol. It runs over AirPlay 2.
- **HAP**: the HomeKit Accessory Protocol. Pairing and the encryption of the connections use it
  (`ratv-hap`).
- **The iPhone remote**: the remote for the Apple TV that is part of iOS. Over Companion, ratv
  sends what the iPhone remote sends
  ([ADR 0045](adr/0045-the-companion-connection-follows-the-iphone-remote.md)).
- **`mediaremoted`**: the daemon of iOS that is the MRP client. Over MRP, ratv sends what
  `mediaremoted` sends ([ADR 0046](adr/0046-mrp-follows-the-ios-mediaremoted.md)).
- **The clients**: `companion::Client` (`crates/ratv/src/companion/client.rs`) and `mrp::Client`
  (`crates/ratv/src/mrp.rs`). Each one holds the connection of its protocol. "A client" is one of
  the two.
- **Handle**: an `AppleTv` value (`crates/ratv/src/apple_tv.rs`). It holds the clients and picks
  the protocol for each call. Clones of a handle share the connections.
- **Task**: a tokio task that runs in the background, see [Tasks](#tasks).
- **Outbox**: the buffer of a client for encoded messages that are not sent yet, see
  [Outbox and requests](#outbox-and-requests).
- **`KeyHold` and `ButtonHold`**: a key that is held down. `KeyHold` is the value from
  `AppleTv::key_down` (`crates/ratv/src/apple_tv.rs`). `ButtonHold` is the same for one client:
  `companion::ButtonHold` and `mrp::ButtonHold`. The key is released when `release` is called or
  the value is dropped.
- **Now playing**: the value that tells what plays, `NowPlaying`. The **merged value** is the one
  from `AppleTv::now_playing`, which combines MRP and Companion.
- **After Home**: after a press of the Home key, which shows the Home Screen.
- **Captions and subtitles**: "captions on or off" is the flag `captions_enabled` that Companion
  reports: text for the spoken words shows on the screen. Some specs and comments call this flag
  "subtitles". "Subtitle" has two more meanings: `NowPlaying::subtitle` is the second title line
  of the item, for example the episode title, and the subtitle languages are the languages that
  the item lists.
- **Scan**: the mDNS scan that finds devices (`discovery::scan`). ADR 0020 says "scan speed" and
  "scan rates" for the speeds of fast forward and rewind.
- **Fake device**: test code that acts as an Apple TV (`crates/ratv/tests/support`).

## Components

Dependencies between the crates (an arrow means "uses"):

```mermaid
flowchart TD
    ratv["ratv<br/>public API, tokio"]
    companion["ratv-companion"]
    airplay["ratv-airplay"]
    mrp["ratv-mrp"]
    discovery["ratv-discovery"]
    hap["ratv-hap"]
    codec["ratv-codec"]
    ratv --> companion & airplay & mrp & discovery & hap & codec
    companion --> hap & codec
    airplay --> hap & codec
    mrp --> codec
    hap --> codec
```

Features of `ratv` turn on the optional crates: `companion` turns on
`ratv-companion`, `mrp` turns on `ratv-airplay` and `ratv-mrp`, `discovery`
turns on `ratv-discovery`. `companion` and `mrp` both turn on `ratv-codec`.
`opus` turns on `mrp` and the Opus encoder of `ratv-mrp`. `ratv-hap` is
always used. See [ADR 0003](adr/0003-one-crate-per-protocol-layer.md).

The protocol crates do no I/O. They take bytes and return bytes. The `ratv`
crate runs them with tokio. See [ADR 0002](adr/0002-protocol-crates-are-sans-io.md).

How a caller uses them. Pairing runs one time. Keep the `Credentials` for
later connections.

```mermaid
flowchart LR
    scan["discovery::scan<br/>mDNS"] -->|"Device → Endpoints"| pair["pair<br/>HAP pair setup, PIN"]
    pair -->|Credentials| connect["AppleTv::connect<br/>HAP pair verify"]
    connect --> comp["Companion<br/>buttons, apps, power,<br/>volume, text, touch, Siri"]
    connect --> ap["AirPlay 2<br/>RTSP, data stream"]
    ap --> mrp["MRP<br/>buttons, now playing, playback,<br/>queue, volume, Siri"]
    comp -->|"state, rate, position,<br/>artwork, captions"| np["AppleTv::now_playing"]
    mrp -->|base value| np
```

`AppleTv` picks the protocol for each call. When that protocol is closed, a
call that the other protocol also supports uses the other one. The table is
in the [README](../crates/ratv/README.md). See
[ADR 0014](adr/0014-apple-tv-picks-the-protocol-per-call.md).

## Module map

The files of `crates/ratv/src`:

| File | Job |
| --- | --- |
| `lib.rs` | Crate root: the module list, the public names and shared argument checks. |
| `apple_tv.rs` | `AppleTv`, `Endpoints`, `Protocol`, `Key`, `KeyHold`, `pair` and `PinPrompt`. Picks the protocol for each call. Holds the playback rules (see [Playback](#playback)). |
| `companion/mod.rs` | The public names of the `companion` module. |
| `companion/client.rs` | `companion::Client`: its background task, its outbox (the messages that are not sent yet, see [Outbox and requests](#outbox-and-requests)), the start and close messages, the text state. |
| `companion/io.rs` | Companion I/O helpers: a write of the queued bytes with a time limit, and one pairing step. |
| `companion/pairing.rs` | Companion pairing: `pair`, `pair_stream` and `PinPrompt`. |
| `companion/siri.rs` | Siri over Companion. |
| `mrp.rs` | `mrp::Client`: its background task, its outbox, MRP pairing over AirPlay and Siri over MRP. |
| `airplay.rs` | The AirPlay 2 connections that MRP uses: control, events and data. Pair verify, SETUP, TEARDOWN. |
| `now_playing.rs` | The task that merges MRP and Companion now playing. |
| `paused_skips.rs` | Skips while paused, sent as seeks. |
| `siri.rs` | `Siri`: one type for Siri over Companion or MRP. |
| `touch.rs` | Swipe timing, touch clock and coordinates for Companion touch events. `SwipeDirection`. |
| `options.rs` | `ClientOptions` and `PairOptions`. |
| `link.rs` | The open or closed state that a client and its task share. Places of queued messages in an outbox. |
| `tcp.rs` | TCP connect, write and close, each with a time limit (see [TCP](#tcp)). |
| `discovery.rs` | `ScanOptions`, `scan` and `scan_until`: the mDNS socket for `ratv-discovery`. |
| `error.rs` | `Error` and `Argument`. |
| `log.rs` | The `session` log span (see [Log spans](#log-spans)). |
| `mac.rs` | `MacAddress`. |
| `rng.rs` | Random numbers and UUIDs, and the ids that stay the same for one pairing. |

The other crates:

| Crate | Job |
| --- | --- |
| `ratv-codec` | Wire formats: binary plist, OPACK, TLV8 and Apple time. |
| `ratv-hap` | HAP pair setup and pair verify, and the frame encryption. |
| `ratv-companion` | Companion frames and their encryption (`Connection`), messages, now playing, pairing frames and text input. |
| `ratv-airplay` | AirPlay 2: HTTP and RTSP messages, the encrypted channel, the session keys and the data stream frames. |
| `ratv-mrp` | MRP messages, the generated protobuf code, the now playing state (`NowPlayingState`), the volume state, artwork, HID and voice messages. |
| `ratv-discovery` | mDNS: DNS messages, the query, and `Collector`, which groups records into devices. |

## Tasks

See [ADR 0007](adr/0007-one-background-task-per-connection.md). The outbox of each task and its
limit are in [Outbox and requests](#outbox-and-requests).

- `companion::Client` and `mrp::Client` each start one background task.
  The task owns the sockets. Clones of a client share it.
- `AppleTv` with Companion starts one more task that merges MRP and
  Companion now playing (`now_playing::spawn` in
  `crates/ratv/src/now_playing.rs`). Each handle from `connect`,
  `from_clients` or `connect_missing` has its own merge task. It stops when
  the last clone of that handle is dropped, or when all its protocols have
  closed.
- `companion::Client::turn_on` can start a short task that presses Wake
  again while the device still reads asleep, for at most about 30 s. It
  owns no socket: it queues the press as a caller does. It holds no client
  while it waits, so it does not keep the connection open.
- Discovery does not start a task. `scan` runs in the task of the caller.

## Outbox and requests

Each client has an **outbox**: a buffer of encoded messages that are not sent yet.

1. A call puts its encoded message in the outbox of the client and wakes the task.
2. The task sends the outbox.
3. The task gives each reply to the call that waits for it.

Replies match by `xid` (Companion) or by identifier (MRP). The `xid` is the transaction id of a
Companion message. It is sent in the `_x` field. An MRP request identifier is a random UUID.
Each MRP message also has its own UUID as unique identifier.

### Outbox limit

The outbox has a limit of 1 MiB. Above it, calls fail with `Error::QueueFull`. Some messages
skip the limit. Most of them are releases: a full outbox must not leave a key, a finger of a
swipe or Siri held. See
[ADR 0033](adr/0033-a-pressed-key-is-always-released-no-release-without-a-press.md).

| Message | Skips the limit |
| --- | --- |
| The releases that `press`, `hold`, `ButtonHold`, `KeyHold`, `tap`, `swipe` and each stroke of `swipe_direction` send, also when the call fails or its future is dropped | Yes |
| The release that Companion `double_tap` sends when it fails or its future is dropped, unless its first down event was not sent | Yes |
| The Siri release over Companion: the Siri key up and `_siriStop`, also the `_siriStop` that a Companion Menu press or Menu click sends while Siri is held | Yes |
| The Siri release over MRP: the Siri button up | Yes |
| The Companion close messages of `close` and of the drop of the last clone (see [Companion close messages](#companion-close-messages)) | Yes |
| The Companion answer to `_siriEndpoint` (see [Requests of the device](#requests-of-the-device)) | Yes |
| Releases sent with `button` or `touch` | No |
| The releases that Companion `double_tap` sends itself, not from its drop guard | No |
| The Companion answer to another request of the device. It is dropped when the outbox is full. | No |
| Every other message | No |

Notes on the releases:

- MRP `double_tap` uses `press`, and `tap` is a `press` of Select.
- A `press` queues its up event together with its down event, both or neither: the limit is
  checked for the down event, and the up event skips it.

### Requests that fail

| Case | Error |
| --- | --- |
| The request is still in the outbox at its time limit. It is removed. | `Error::SendTimeout` |
| The request left the outbox and gets no answer within `timeout`. | `Error::NoAnswer` |
| The connection closes while the request is still in the outbox. | `Error::Closed` |
| The connection closes after the request left the outbox. | `Error::Disconnected` |

After `Error::SendTimeout` or `Error::NoAnswer` the connection stays open, unless Companion
closes it after silent timeouts (see [No answer](#no-answer)).

### Requests of the device

The Companion task answers each request of the device with the error of a request without a
handler, as the iPhone remote does. A request without an `_x` that fits in 32 bits gets no
answer.

The answer to `_siriEndpoint` is this error too. ratv sends it in the form that tvOS 27.3 uses
when it answers an unknown request. The table in
[Outbox limit](#outbox-limit) tells which of these answers skip the limit.

## Channels

- Device data goes to the callers through `watch` channels (now playing,
  volume) and `broadcast` channels (Companion events, MRP messages).
- The sizes of the `broadcast` channels are in [Limits](#limits).

## Connection

The life cycle of one client connection. `Link` in
`crates/ratv/src/link.rs` holds the open or closed state from the start of
the background task. The task closes it when it ends.

```mermaid
stateDiagram-v2
    [*] --> Connecting: connect
    Connecting --> Connecting: step stalled [one new try]
    Connecting --> [*]: failed
    Connecting --> Open: handshake done
    Open --> Closed: close
    Open --> Closed: device disconnects, read or write error
    Open --> Closed: no answer
    Open --> Closed: last clone dropped [clean close, at most 1 s]
    Closed --> [*]
```

The caller owns reconnects after a close. See
[ADR 0010](adr/0010-the-caller-owns-reconnects.md).

### Connect

`AppleTv::connect` connects both protocols in parallel and keeps the ones
that connect. `AppleTv::connect_missing` connects only the protocols that
are not open, and returns a new handle.

#### Time limits

See [ADR 0008](adr/0008-every-socket-operation-has-a-time-limit.md).

- Each connect step has the time limit `ClientOptions::connect_timeout`
  (default: `timeout`).
- With `ClientOptions::stall_timeout` below that limit, the first try uses the stall limit. If a
  step stalls, the connect starts again one time with the full limit.
- `companion::Client::connect_stream` does not start again.

#### Companion

The connect sends the start messages in the order of the iPhone remote. Some of them are
`_interest` events. An `_interest` event is a Companion event that adds or removes
registrations for events of the device. Each registration is its own `_interest` event with one
name.

Connect steps of Companion:

1. TCP connect.
2. HAP pair verify.
3. Start the task.
4. Queue these start messages, all at once:
   1. system info
   2. session
   3. TV remote session
   4. each event registration next to its fetch:
      - `MediaControlStatus` and `FetchMediaControlStatus`
      - Siri status and its fetch
      - the power state fetch, then `TVSystemStatus` and `SystemStatus`
      - supported actions and their fetch
      - now playing and its fetch
5. Queue these, in this order, when the TV remote session is answered, also with an error, or
   at the limit of the connect step:
   1. touch start
   2. the three text registrations (`_tiStarted`, `_tiStopped` and `_tiC`)
   3. text input start

These are 19 start messages: 10 requests and 9 `_interest` events. One limit holds for all
start requests.

| Start message | When it fails |
| --- | --- |
| System info, session | The connect fails. They are required. |
| One of the 9 event registrations that cannot be queued | The connect fails. |
| Every other request | It is optional: one that fails or gets no answer in time is skipped and does not fail or restart the connect. |

#### Media control form

The answer to `FetchMediaControlStatus` sets the media control form of the Companion
connection, one time.

| Answer to the fetch | Form | Commands | Flags |
| --- | --- | --- | --- |
| Without an error, within the limit of the connect step | Status form | `MediaControlCommand` | From that answer and from `MediaControlStatus` events |
| Else | Legacy form | `_mcc` | From `_iMC` events |

- In the legacy form the connect queues one more `_interest` event, for `_iMC`, when the form
  is set. This registration is optional.
- A command has no fallback to the other form.
- The task reads the answer to the fetch, so the form and the flags change in the order in which
  the device sent its messages.
- An event of the form that is not in use is ignored.
- `refresh` asks for the flags in the form in use (`FetchMediaControlStatus`, or the `_iMC`
  registration) and does not wait for them.

#### MRP

Connect steps of MRP:

1. AirPlay control connection.
2. HAP pair verify.
3. SETUP of the event connection.
4. RECORD and SETUP of the data connection.
5. `DEVICE_INFO` and its answer. The device info has the values that `mediaremoted` of iOS
   sends.
6. The task starts and sends the start messages: connection state, client updates, keyboard
   session, volume queries. The connect does not wait for their answers.

Two answers of the device change these steps (`crates/ratv/src/airplay.rs`):

- **Access denied.** The device answers the first pair verify message with status 200 and an
  empty body. The connect fails, and `Error::is_access_denied` is true for the error. An
  Apple TV 4K with tvOS 27.3.1 answers so when "Allow Access" in its AirPlay settings is "Only
  People Sharing This Home".
- **AirPlay password.** The device answers the first SETUP with a password challenge. The SETUP
  is sent once more with the answer for `ClientOptions::airplay_password`, and every later
  request carries an answer too.

| Case | True for the error |
| --- | --- |
| The device asks for the password and the option is `None` | `Error::is_password_required` |
| Status 401 for a request with an answer | `Error::is_password_rejected` |
| Status 453 for a request with an answer | `Error::is_password_locked` |

The MRP task keeps the encoded player path of the active player for commands and queue
requests. A player path is the MRP value that names the origin, the app and the player that a
message is for.

- The task builds the path at connect and once per read, before it sends the now playing value,
  and only when the active player changed.
- Its lock and the outbox lock are never held together.
- The commands of `play_apple_music_songs` do not use this path. Each of them carries its own
  player path that names only the Music app (`com.apple.TVMusic`), because another app can be
  the active one. A message with its own player path is sent as it is.

#### A connect that fails

- A connect that fails before the task starts does a clean close of the
  open connections, in at most 1 s, before it returns. MRP sends TEARDOWN
  first if pair verify is done.
- When a step stalls, the connections are dropped at once, so that the new try does not wait.
- A Companion connect that fails after the task started drops the client. The task then closes
  as when the last clone is dropped (see [Last clone dropped](#last-clone-dropped)), so the new
  try does not wait for it.

### No answer

- Companion: when `ClientOptions::max_silent_timeouts` requests
  in sequence (default 2) get no answer, and the device sends nothing in
  that time, the task ends with `Error::NoAnswer`. `0` turns this off.
- MRP: the task sends a feedback request every 2 s. When no
  control data comes for more than 10 s after the first feedback request
  without an answer, the task ends with `Error::NoAnswer`.
- A write that the device does not read within
  `ClientOptions::write_timeout` (default 10 s) ends the task with
  `Error::Timeout`.

### Close

See [ADR 0009](adr/0009-connections-close-cleanly-within-one-second.md).

A clean close shuts down the write side and reads until the device
closes. A socket that is closed with unread data sends a reset, and the
device can then lose data that it has not read yet.

A `Siri` and a `ButtonHold` or `KeyHold` hold a client clone, so
dropping the other clones does not close the connection while they exist.

#### When the task ends

- Waiting requests fail at once.
- The `watch` and `broadcast` receivers close (a `watch` receiver keeps the last value).
- `closed` returns the reason.

This also happens when the task panics or is dropped. After a panic, `closed` returns
`Error::TaskPanicked`. After a drop, it returns `None`, as after `close`.

When a task ends with an error, it first sets the reason, so `closed`
returns at once. Then it does a clean close (at most 1 s). MRP sends no
`Disconnected` state and no TEARDOWN here.

#### Companion close messages

`close` on Companion and the drop of the last clone send the close messages of the iPhone
remote. They are queued in this order, and only when a session exists: the device answered the
session start in time without an error, and the task still runs.

1. `TVRCSessionStop`.
2. One `_interest` event each that removes `SupportedActions`, `NowPlayingInfo`, `SiriStatus`
   and `MediaControlStatus`. None for `TVSystemStatus` and `SystemStatus`.
3. One `_interest` event that removes `_iMC`, in the legacy media control form.
4. One `_interest` event each that removes the text registrations `_tiStarted`, `_tiStopped`
   and `_tiC`, when the connect queued their registration.
5. `_tiStop`, when the text session is started.
6. `_touchStop` with the touch id of the `_touchStart` answer of the connect, when that answer
   came in time with an id.
7. `_sessionStop`, last.

These are at most 12 messages: `TVRCSessionStop`, seven `_interest` events and one more for
`_iMC`, `_tiStop`, `_touchStop` and `_sessionStop`. They are queued once for a connection. They
skip the outbox limit (see [Outbox limit](#outbox-limit)).

#### `close` on Companion

1. It queues the close messages 1 to 6, all at once.
2. It waits for their answers at most 2 s.
3. It sends `_sessionStop` and waits for its answer.
4. The task sends the rest of the outbox and does a clean close (at most 1 s).
5. `close` returns.

- All waits end at `timeout` from the call, and errors and missing answers are ignored.
- A close request that is not sent in time stays queued.
- A second `close` sends no close messages and waits for the close.
- A dropped `close` future queues the rest at once, `_sessionStop` last.

#### `close` on MRP

1. It sends the rest of the outbox.
2. It sends the connection state `Disconnected`.
3. It sends TEARDOWN.
4. It does a clean close of the control, event and data connections at the same time.

TEARDOWN and the close take at most 1 s.

In both `close` calls, each write of the outbox takes at most
`write_timeout`. A write that already runs ends first.

#### Last clone dropped

When the last clone of a client is dropped, the task closes as for
`close`, in the background, while the runtime runs.

- On Companion it queues the same close messages in the same order, all of them at once,
  `_sessionStop` last, and does not wait for their answers.
- A task that still runs after 1 s (`CLOSE_LIMIT` in `crates/ratv/src/link.rs`) is dropped,
  which drops the sockets without a clean close.

## TCP

Every TCP connect, write and close goes through three functions in `crates/ratv/src/tcp.rs`.
`clippy.toml` blocks the direct calls of tokio and `std` (`disallowed-methods`). Reads call
tokio directly. See
[ADR 0008](adr/0008-every-socket-operation-has-a-time-limit.md).

| Function | What it does |
| --- | --- |
| `tcp::connect` | Connects with a time limit, turns off Nagle's algorithm and turns on keepalive. |
| `tcp::write_all` | Writes and flushes with a time limit. Fails with `Error::Timeout`. |
| `tcp::close_gracefully` | The clean close: shuts down the write side, then reads until the device closes, a read fails or the limit passes. |

Keepalive finds a device that is gone without closing the connection, for example after a power
loss.

| Setting | Value | Where |
| --- | --- | --- |
| Idle time before the first keepalive probe (`KEEPALIVE_TIME`) | 10 s | All systems |
| Time between probes | 5 s | The systems that `with_probes` lists, for example Linux, Android, macOS and Windows. Other systems keep their own values. |
| Probes without an answer before the connection fails | 3 | The same systems |
| Time that sent data can wait for an acknowledgement (`USER_TIMEOUT`) | 25 s | Linux and Android only |

- On most systems, keepalive finds the device in about 25 s.
- Keepalive may not run while sent data waits for an acknowledgement. On Linux and Android the
  `USER_TIMEOUT` covers this case.
- Options that the system refuses are skipped.

## Limits

Every queue, buffer and frame has a bound. For data from the device, see
[ADR 0005](adr/0005-data-from-the-device-is-untrusted-and-bounded.md). This table has the sizes
and counts. The time limits are in [Connection](#connection) and [TCP](#tcp).

| Limit | Constant | Value | File |
| --- | --- | --- | --- |
| Companion outbox | `MAX_OUTBOX` | 1 MiB | `crates/ratv/src/companion/client.rs` |
| MRP outbox | `MAX_OUTBOX` | 1 MiB | `crates/ratv/src/mrp.rs` |
| Companion events in the `broadcast` channel | `EVENT_CAPACITY` | 32 | `crates/ratv/src/companion/client.rs` |
| MRP messages in the `broadcast` channel | `MESSAGE_CAPACITY` | 64 | `crates/ratv/src/mrp.rs` |
| MRP voice packets kept until the device records | `MAX_PENDING` | 1500 (30 s) | `crates/ratv/src/mrp.rs` |
| One MRP message, sent or received | `MAX_MESSAGE_LEN` | 4 MiB | `crates/ratv-airplay/src/datastream.rs` |
| Encoded MRP player path that is sent | `MAX_PLAYER_PATH_LEN` | 12288 bytes | `crates/ratv-mrp/src/envelope.rs` |
| One received Companion frame | `DEFAULT_MAX_FRAME_LEN` | 1 MiB | `crates/ratv-companion/src/connection.rs` |
| One sent Companion message | `MAX_MESSAGE_LEN` | 16 MiB less 17 bytes | `crates/ratv-companion/src/connection.rs` |
| Start line and headers of an HTTP or RTSP message | `MAX_HEAD_LEN` | 16 KiB | `crates/ratv-airplay/src/http.rs` |
| Body of an HTTP or RTSP message | `MAX_BODY_LEN` | 1 MiB | `crates/ratv-airplay/src/http.rs` |
| Receive buffer for one mDNS packet | `MAX_PACKET` | 9000 bytes | `crates/ratv/src/discovery.rs` |
| Service instances that a scan keeps | `MAX_INSTANCES` | 1024 | `crates/ratv-discovery/src/collector.rs` |
| Hosts with an address that a scan keeps | `MAX_HOSTS` | 1024 | `crates/ratv-discovery/src/collector.rs` |
| Addresses kept for one host | `MAX_ADDRESSES` | 16 | `crates/ratv-discovery/src/collector.rs` |
| Skipped frames kept in `Error::PairingStep` | `MAX_SKIPPED` | 8 | `crates/ratv/src/companion/io.rs` |

- Each outbox is checked before a push, so it can be larger than its limit by one message, and
  by the messages that skip the limit.
- An MRP message over its limit is not queued: the call fails with `Error::InvalidArgument`.
- A Companion message over its limit is not queued either.
- The parsers of the protocol crates have more limits of their own, for example `MAX_DEPTH` and
  `MAX_VALUES` in `crates/ratv-codec/src/bplist.rs`.

## Pairing

`pair` in `crates/ratv/src/apple_tv.rs` uses Companion if the `Endpoints` have it, else AirPlay
(`companion/pairing.rs`, `mrp.rs`). The pair setup itself is in `ratv-hap`.

`PinPrompt::finish` takes the PIN that the device shows. A device that requires an AirPlay
password shows no PIN: `PinPrompt::finish_with_password` then uses the password as the secret.

## Text input

A Companion connection has one text session.

- The connect sends `_tiStart` one time.
- A text call sends `_tiStart` only while the session is not started (no answer in time, or an
  error answer).
- No text call sends `_tiStop`.
- At most one `_tiStart` waits. The task reads its answer, and each text call that waits for it
  gets the same result, at most after `timeout`.

A Companion client keeps the state of the focused text field. The state is one of:

- no field
- one field: the text before and after the cursor, the title, the secure flag and the session
  UUID
- not readable

How the state is used:

- The task sets the state from the `_tiStart` answer and from the `_tiStarted`, `_tiStopped`
  and `_tiC` events of the device.
- `text` and `text_field` read it and send no request.
- A text change sends one `_tiC` event and applies the same change to the kept state, in one
  step under the lock of the text state, so text calls can run at the same time.
- The kept text is at most one sent Companion message (`MAX_MESSAGE_LEN`, about 16 MiB).
- The state is dropped when the connection closes.
- Lock order: the text state, then the outbox.

## Playback

`AppleTv` adds rules to the two protocols, because apps differ in the commands they
handle. The rules for users are in the [README](../crates/ratv/README.md). The reasons are in
[ADR 0020](adr/0020-playback-follows-the-apps-command-list.md),
[ADR 0038](adr/0038-a-skip-while-paused-is-a-seek.md) and
[ADR 0048](adr/0048-play-pause-can-press-the-key-when-nothing-plays.md).

A handle keeps three values for this. Its clones share them.

| Value | What it holds |
| --- | --- |
| `Policy` | The settings from `ClientOptions`: `state_wait`, `skip_only_apps`, `seek_skips_while_paused` and `play_pause_key_when_nothing_plays`. |
| `Scrubs` | What the last `begin_fast_forward` or `begin_rewind` did, per direction: started, skipped or not known. |
| `PausedSkips` | The chain of seeks that were sent while paused, for a `skip`, a `seek` or a chapter call (`crates/ratv/src/paused_skips.rs`). |

The rules:

- **Command list.** Playback calls check the command list of the app (`NowPlaying::commands`).
  If the app does not list a command, the call uses another way to do the same, for example a
  key press. Shuffle and repeat calls fail with `Error::NotListed` instead. Without a command
  list, the calls send the command. The chapter calls seek to the chapter start when the
  command is not listed, also without a command list. `set_playback_rate` sends only rates the
  app lists, and fails with `Error::NotListed` otherwise, also without a command list.
- **Wait for the list.** Right after the MRP connect, a playback call first waits until the
  list arrives, at most until `ClientOptions::state_wait` after the connect (default 1 s).
- **Skip while paused.** With `seek_skips_while_paused` (the default), `skip` on a paused item
  sends a seek. This needs all of: the position is known, MRP is open, the app lists
  `SeekToPlaybackPosition`, and the app is not in `skip_only_apps`. A skip within 3 s of the
  last seek of the chain (from a `skip`, a `seek` or a chapter call while paused) builds on the
  target of that seek, if the item is the same and the reported position is at most 0.5 s
  outside the range of the chain.
- **Fast forward and rewind.** `begin_fast_forward` and `begin_rewind` skip instead when both
  of these hold: the app lists the skip, and the app either does not list the command or is in
  `skip_only_apps`. `Scrubs` keeps this, so the `end_*` call after a skip sends nothing.
- **Play/pause.** With `play_pause_key_when_nothing_plays`, `play_pause` presses the
  `PlayPause` key when nothing plays.

A handle from `connect_missing` keeps the `Policy`. With a new MRP connection it starts with
new `Scrubs` and a new `PausedSkips`.

## Siri

`AppleTv::start_siri` uses Companion if it is open, else MRP. `Siri` in
`crates/ratv/src/siri.rs` wraps the type of the protocol in use. See
[ADR 0016](adr/0016-siri-uses-companion-first.md) and
[ADR 0044](adr/0044-companion-siri-follows-the-iphone-remote.md).

| | Companion (`companion/siri.rs`) | MRP (`mrp.rs`) |
| --- | --- | --- |
| Start | A click of the Siri key, the press of the Siri key, then `_siriStart` | Registers a voice input device on first use, then the Siri button down |
| Audio | Events of 100 ms (5 packets of 20 ms), no faster than real time | Kept until the device records, for up to 30 s (`MAX_PENDING`), then sent |
| Release | The Siri key up, then `_siriStop` | The Siri button up |

- Over Companion, after a Menu press ended the Siri session, the release is only the key up.
- The release skips the outbox limit on both paths (see [Outbox limit](#outbox-limit)).
- A client has at most one `Siri` at a time: a second start fails with `Error::SiriActive`.

## Now playing

See [ADR 0022](adr/0022-now-playing-is-mrp-with-companion-merged.md).

- With MRP and Companion, MRP gives the base value. When both protocols
  name the same item, Companion sets the state, rate and position if it
  changed them last, and gives the artwork and whether captions are on.
  Companion reports state changes about 0.5 s sooner.
- After Home, MRP can still name an app, or name an older app, but no
  title. The merged value is then empty if Companion says that nothing
  plays (stopped, or no state and no title after it sent data), unless MRP
  named another app after that and that app plays.
  - An app that MRP names after the last change of the Companion state or
    title is shown when it plays. A change of only the Companion rate, or
    of only the MRP state, does not count.
  - When the handle is made while Companion is known and empty, the first
    app that MRP names within 2 s does not count either.
  - If the app stops playing before MRP sends its title, the value is
    empty again.
- With Companion only, the merged value is the Companion data.
- The MRP task sends its first now playing value when the state that the
  device sends at connect is complete: the reply to `CLIENT_UPDATES_CONFIG`
  came, and the active player has its item or the reply to the item request
  came. A timer ends this wait 0.5 s after connect. The first value counts
  as a change, also when it is empty.
- Until MRP sent its first value, the merged value has the Companion data
  and `now_playing_known` is false. If the state of the device comes after
  the 0.5 s limit, the first MRP value is empty, and the merged value can
  be empty and known until the state comes.
- When Companion closes, the merged value has MRP data only.
- When MRP closes, the merged value has Companion data only.
- The MRP task asks for the queue details when the item changes, because
  pushed items often lack languages, chapters and next items. It asks for
  the item when the active player has a state but no item: a new connection
  gets no item for a paused player in the background. It does not ask the
  same player again until that player had an item or another player was
  active. It asks for the volume again when the output device changes.

## Log spans

See [ADR 0011](adr/0011-logs-use-tracing-with-session-spans.md).

Each connection and pairing has a `session` span with `protocol`, `id` and
`addr` (`crates/ratv/src/log.rs`). A connection or pairing on a given stream
has no `addr`. `AppleTv::connect` and `connect_missing` have a `session`
span with `protocol="apple tv"` and `id`, without `addr`. The spans of
their connections are inside it. After `connect_missing`, protocols that
stayed open keep the span of the earlier connect.

The `session` spans have level `error`, so they are on at every log level
except `off`. A `warn` line still shows the fields of its `session` span
when the filter is `info` or `warn`. The span target is `ratv::log`: a filter
for only one module, for example `ratv::mrp=debug`, turns the spans off, so
use a filter for `ratv`. With span events on, for example `FmtSpan::NEW`,
these events have level `ERROR`. If the `log` feature of `tracing` is on and
no `tracing` subscriber is set, each new `session` span is a `log` record at
level `error`.

## Tests and tools

- The integration tests are in `crates/ratv/tests`. Their fake devices are in
  `crates/ratv/tests/support`. The fuzz targets are in `fuzz/fuzz_targets`. `tools/proto-gen`
  writes the generated MRP code of `ratv-mrp`
  ([ADR 0013](adr/0013-mrp-code-is-generated-and-committed.md)).
  [CONTRIBUTING.md](../CONTRIBUTING.md) has the rules and the commands.
- The benchmarks use `criterion`. They are in the `benches` folder of `ratv-codec`, `ratv-hap`,
  `ratv-companion` and `ratv-mrp`. Run the ones of a crate with `cargo bench -p <crate>`.
- [mrp-virtual-touch.md](mrp-virtual-touch.md) has notes and code for MRP touch. tvOS
  26.6.1, 27.2.1 and 27.3 did not accept MRP touch, so ratv does not have it.
