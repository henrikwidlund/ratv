# Architecture

How the library works. The diagrams show the main paths only. The code is
the reference.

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
always used.

The protocol crates do no I/O. They take bytes and return bytes. The `ratv`
crate runs them with tokio.

How a client uses them. Pairing runs one time. Keep the `Credentials` for
later connections.

```mermaid
flowchart LR
    scan["discovery::scan<br/>mDNS"] -->|"Device → Endpoints"| pair["pair<br/>HAP pair setup, PIN"]
    pair -->|Credentials| connect["AppleTv::connect<br/>HAP pair verify"]
    connect --> comp["Companion<br/>buttons, apps, power,<br/>volume, text, touch, Siri"]
    connect --> ap["AirPlay 2<br/>RTSP, data stream"]
    ap --> mrp["MRP<br/>buttons, now playing, playback,<br/>queue, volume, Siri"]
    comp -->|"state, rate, position,<br/>artwork, subtitles"| np["AppleTv::now_playing"]
    mrp -->|base value| np
```

`AppleTv` picks the protocol for each call. When that protocol is closed, a
call that the other protocol also supports uses the other one. The table is
in the README.

## Tasks

- `companion::Client` and `mrp::Client` each start one background task.
  The task owns the sockets. Clones of a client share it.
- `AppleTv` with Companion starts one more task that merges MRP and
  Companion now playing (`now_playing::spawn` in
  `crates/ratv/src/now_playing.rs`). Each handle from `connect`,
  `from_clients` or `connect_missing` has its own merge task. It stops when
  the last clone of that handle is dropped, or when all its protocols have
  closed.
- A call puts its encoded message in the outbox of the client and wakes the
  task. The task sends the outbox and gives each reply to the call that
  waits for it. Replies match by `xid` (Companion) or by identifier (MRP).
  An MRP request identifier is a random UUID. Each MRP message also has
  its own UUID as unique identifier.
- The outbox has a limit of 1 MiB. Above it, calls fail with
  `Error::QueueFull`. These messages skip the limit (releases sent with
  `button` or `touch` do not):
  - the releases that `press`, `hold`, `ButtonHold`, `KeyHold`, `tap`,
    `swipe` and each stroke of `swipe_direction` send, also when the call
    fails or its future is dropped (MRP `double_tap` uses `press`, and
    `tap` is a `press` of Select). A Companion `press` queues its up event
    together with its down event, both or neither: the limit is checked
    for the down event, and the up event skips it.
  - the release that Companion `double_tap` sends when it fails or its
    future is dropped, unless its first down event was not sent
  - the Siri release: the Siri key up and `_siriStop` over Companion, also
    the `_siriStop` that a Companion Menu press or Menu click sends while
    Siri is held
  - the Companion close messages of `close` and of the drop of the last
    clone: `TVRCSessionStop`, the seven `_interest` events that remove
    registrations (three of them the text registrations `_tiStarted`,
    `_tiStopped` and `_tiC`), one more for `_iMC` in the legacy media
    control form, `_tiStop`, `_touchStop` and `_sessionStop`
    (at most 12, queued once for a connection)
  - the Companion answer to `_siriEndpoint`, which is the error of a
    request without a handler, as tvOS gives it. The same answer to another
    request of the device is dropped when the outbox is full.
- A request that is still in the outbox at its time limit is removed and
  fails with `Error::SendTimeout`. A request that left the outbox and gets no
  answer within `timeout` fails with `Error::NoAnswer`. The connection stays
  open, unless Companion closes it after silent timeouts (see "No answer,
  Companion" below).
- When the connection closes while a request waits, the request fails with
  `Error::Closed` if it was still in the outbox, else with
  `Error::Disconnected`.
- A Companion connection has one text session. The connect sends
  `_tiStart` one time. A text call sends `_tiStart` only while the session
  is not started (no answer in time, or an error answer), and no text call
  sends `_tiStop`. At most one `_tiStart` waits; the task reads its answer,
  and each text call that waits for it gets the same result, at most after
  `timeout`.
- A Companion client keeps the state of the focused text field: no field,
  one field (text before and after the cursor, title, secure flag and the
  session UUID), or not readable. The task sets the state from the `_tiStart`
  answer and from the `_tiStarted`, `_tiStopped` and `_tiC` events of the
  device. `text` and `text_field` read it and send no request. A text
  change sends one `_tiC` event and applies the same change to the kept
  state, in one step under the lock of the text state, so text calls can
  run at the same time. The kept text is at most one Companion message
  (about 16 MiB). The state is dropped when the connection closes. Lock
  order: the text state, then the outbox.
- Device data goes to the callers through `watch` channels (now playing,
  volume) and `broadcast` channels (Companion events, MRP messages).
- Discovery does not start a task. `scan` runs in the task of the caller.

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

- Connect steps of Companion: TCP connect, HAP pair verify, start the task,
  then the start messages in the order of the iPhone remote, all queued at
  once: system info, session, TV remote session, then each event
  registration next to its fetch (`MediaControlStatus` and
  `FetchMediaControlStatus`; Siri status and its fetch; the
  power state fetch, then `TVSystemStatus` and `SystemStatus`; supported
  actions and their fetch; now playing and its fetch). Each registration is
  its own `_interest` event with one name. Touch start, the three text
  registrations (`_tiStarted`, `_tiStopped` and `_tiC`) and text input
  start are queued in this order when the TV remote session is answered,
  also with an error, or at the limit of the connect step. These are 19
  start messages: 10 requests and 9 `_interest` events. One limit holds for
  all start requests.
  System info and session are required, and an event registration that
  cannot be queued fails the connect. The other requests are optional: one
  that fails or gets no answer in time is skipped and does not fail or
  restart the connect.
- The answer to `FetchMediaControlStatus` sets the media control form of
  the Companion connection, one time. Answered without an error within the
  limit of the connect step: the status form (commands as
  `MediaControlCommand`, flags from that answer and from
  `MediaControlStatus` events). Else: the legacy form (commands as `_mcc`,
  flags from `_iMC` events). In the legacy form the connect queues one
  more `_interest` event, for `_iMC`, when the form is set; this
  registration is optional. A command has no fallback to the other form.
  The task reads the answer to the fetch, so the form and the flags change
  in the order in which the device sent its messages. An event of the form
  that is not in use is ignored. `refresh` asks for the flags in the form
  in use (`FetchMediaControlStatus`, or the `_iMC` registration) and does
  not wait for them.
- The Companion task answers each request of the device with the error of
  a request without a handler, as the iPhone remote does. A request without
  an `_x` that fits in 32 bits gets no answer.
- Connect steps of MRP: AirPlay control connection, HAP pair verify, SETUP
  of the event connection, RECORD and SETUP of the data connection,
  `DEVICE_INFO` and its answer. Then the task starts and sends the start
  messages (connection state, client updates, keyboard session, volume
  queries). The connect
  does not wait for their answers. The device info has the values that
  `mediaremoted` of iOS sends.
- The MRP task keeps the encoded player path of the active player for
  commands and queue requests. It builds the path at connect and once per
  read, before it sends the now playing value, and only when the active
  player changed. Its lock and the outbox lock are never held together.
- Each connect step has the time limit `ClientOptions::connect_timeout`
  (default: `timeout`). With `ClientOptions::stall_timeout` below that limit,
  the first try uses the stall limit. If a step stalls, the connect starts
  again one time with the full limit. `companion::Client::connect_stream`
  does not start again.
- `AppleTv::connect` connects both protocols in parallel and keeps the ones
  that connect. `AppleTv::connect_missing` connects only the protocols that
  are not open, and returns a new handle.
- No answer, Companion: when `ClientOptions::max_silent_timeouts` requests
  in sequence (default 2) get no answer, and the device sends nothing in
  that time, the task ends with `Error::NoAnswer`. `0` turns this off.
- No answer, MRP: the task sends a feedback request every 2 s. When no
  control data comes for more than 10 s after the first feedback request
  without an answer, the task ends with `Error::NoAnswer`.
- A write that the device does not read within
  `ClientOptions::write_timeout` (default 10 s) ends the task with
  `Error::Timeout`.
- When the task ends, waiting requests fail at once, the `watch` and
  `broadcast` receivers close (a `watch` receiver keeps the last value),
  and `closed` returns the reason. This also happens when the task panics
  or is dropped. After a panic, `closed` returns `Error::TaskPanicked`.
  After a drop, it returns `None`, as after `close`.
- A clean close shuts down the write side and reads until the device
  closes. A socket that is closed with unread data sends a reset, and the
  device can then lose data that it has not read yet.
- `close` on Companion sends the close messages of the iPhone remote, all
  queued at once: `TVRCSessionStop`; one `_interest` event each that
  removes `SupportedActions`, `NowPlayingInfo`, `SiriStatus` and
  `MediaControlStatus`, and `_iMC` in the legacy media control form
  (none for `TVSystemStatus` and `SystemStatus`); one `_interest` event
  each that removes `_tiStarted`, `_tiStopped` and `_tiC`, when the
  connect queued their registration; `_tiStop` when the text session is
  started; `_touchStop`
  with the touch id of the `_touchStart` answer of the connect, when that
  answer came in time with an id. It waits
  for their answers at most 2 s, then sends `_sessionStop` and waits for
  its answer. All waits end at `timeout` from the call, and errors and
  missing answers are ignored. A close request that is not sent in time
  stays queued. The close messages are queued once for a connection: a
  second `close` sends none and waits for the close. A dropped `close`
  future queues the rest at once, `_sessionStop` last. Then the task sends
  the rest of the outbox and does a clean close (at most 1 s). Then
  `close` returns.
- `close` on MRP sends the rest of the outbox, then the connection state
  `Disconnected`, then TEARDOWN. Then it does
  a clean close of the control, event and data connections at the same
  time. TEARDOWN and the close take at most 1 s.
- In both `close` calls, each write of the outbox takes at most
  `write_timeout`. A write that already runs ends first.
- When a task ends with an error, it first sets the reason, so `closed`
  returns at once. Then it does a clean close (at most 1 s). MRP sends no
  `Disconnected` state and no TEARDOWN here.
- When the last clone of a client is dropped, the task closes as for
  `close`, in the background, while the runtime runs. It queues the same
  Companion close messages in the same order, `_sessionStop` last, and does
  not wait for their answers. A task that still runs after 1 s
  (`CLOSE_LIMIT` in `crates/ratv/src/link.rs`) is dropped, which drops the
  sockets without a clean close.
- A connect that fails before the task starts does a clean close of the
  open connections, in at most 1 s, before it returns. MRP sends TEARDOWN
  first if pair verify is done. When a step stalls, the connections are
  dropped at once, so that the new try does not wait. A Companion connect
  that fails after the task started drops the client. The task then closes
  as when the last clone is dropped, so the new try does not wait for it.
- A `Siri` and a `ButtonHold` or `KeyHold` hold a client clone, so
  dropping the other clones does not close the connection while they exist.

## Now playing

- With MRP and Companion, MRP gives the base value. When both protocols
  name the same item, Companion sets the state, rate and position if it
  changed them last, and gives the artwork and whether subtitles are on.
  Companion reports state changes about 0.5 s sooner.
- After Home, MRP can still name an app, or name an older app, but no
  title. The merged value is then empty if Companion says that nothing
  plays (stopped, or no state and no title after it sent data), unless MRP
  named another app after that and that app plays.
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

Each connection and pairing has a `session` span with `protocol`, `id` and
`addr` (`crates/ratv/src/log.rs`). A connection or pairing on a given stream
has no `addr`. `AppleTv::connect` and `connect_missing` have a `session`
span with `protocol="apple tv"` and `id`. The spans of their connections are
inside it. After `connect_missing`, protocols that stayed open keep the span
of the earlier connect.

The `session` spans have level `error`, so they are on at every log level
except `off`. A `warn` line still shows the fields of its `session` span
when the filter is `info` or `warn`. The span target is `ratv::log`: a filter
for only one module, for example `ratv::mrp=debug`, turns the spans off, so
use a filter for `ratv`. With span events on, for example `FmtSpan::NEW`,
these events have level `ERROR`. If the `log` feature of `tracing` is on and
no `tracing` subscriber is set, each new `session` span is a `log` record at
level `error`.
