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

The `companion`, `discovery` and `mrp` features turn on the optional
crates. `ratv-hap` is always used.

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
    ap --> mrp["MRP<br/>now playing, playback,<br/>queue, volume, Siri"]
    comp -->|state, position, artwork| np["AppleTv::now_playing"]
    mrp -->|metadata| np
```

## Tasks

- `companion::Client` and `mrp::Client` each start one background task.
  The task owns the sockets. Clones of a client share it.
- `AppleTv` with Companion starts one more task that merges MRP and
  Companion now playing (`now_playing::spawn` in
  `crates/ratv/src/now_playing.rs`).
- A call puts its encoded message in the outbox of the client and wakes the
  task. The task sends the outbox and gives each reply to the call that
  waits for it. Replies match by `xid` (Companion) or by identifier (MRP).
- The outbox has a limit of 1 MiB. Above it, calls fail with
  `Error::QueueFull`. These skip the limit: the releases that `press`,
  `hold`, `swipe` and `tap` send, also when their future is dropped (MRP
  `double_tap` uses `press`); the release that Companion `double_tap` sends
  when its future is dropped; the Siri release; the screensaver key up; the
  Companion session stop request of `close` and of the drop of the last
  clone; and the Companion reply to `_siriEndpoint`. Releases sent with
  `button` or `touch` do not skip it.
- A request that is still in the outbox at its time limit is removed and
  fails with `Error::SendTimeout`.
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
  then the start requests (system info, touch, session, TV remote, text
  input, events, power state, supported actions, now playing). Optional
  requests that fail do not fail the connect.
- Connect steps of MRP: AirPlay control connection, HAP pair verify, SETUP
  of the event and data connections, `DEVICE_INFO` and the start messages,
  then the task starts.
- Each connect step has the time limit `ClientOptions::connect_timeout`
  (default: `timeout`). With `ClientOptions::stall_timeout` below that limit,
  the first try uses the stall limit. If a step stalls, the connect starts
  again one time with the full limit. `companion::Client::connect_stream`
  does not start again.
- `AppleTv::connect` connects both protocols in parallel and keeps the ones
  that connect. `AppleTv::connect_missing` connects only the protocols that
  are not open, and returns a new handle.
- No answer, Companion: requests one after the other time out while the
  device sends nothing (`ClientOptions::max_silent_timeouts`). The task
  then ends with `Error::NoAnswer`.
- No answer, MRP: the task sends a feedback request every 2 s. When no
  control data comes for more than 10 s after the first feedback request
  without an answer, the task ends with `Error::NoAnswer`.
- When the task ends, waiting requests fail at once, the value receivers
  close, and `closed` returns the reason. This also happens when the task
  panics or is dropped.
- When the last clone of a client is dropped, the task closes as for
  `close`, in the background, while the runtime runs. It does not wait for
  the answer to the Companion session stop request. A task that still runs
  after 1 s (`CLOSE_LIMIT` in `crates/ratv/src/link.rs`) is dropped, which
  drops the sockets without a clean close.
- `close` on Companion sends a session stop request and waits for the
  answer (at most `timeout`). A stop request that is not sent within
  `timeout` is queued again without a wait for the answer. Then `close`
  sends the rest of the outbox. Then it
  shuts down the write side and reads until the device closes (at most
  1 s), before `close` returns. When the Companion task ends with an
  error, it shuts down and reads in the same way after `closed` returns
  the reason.
- `close` on MRP sends the rest of the outbox, then TEARDOWN. Then it
  shuts down the write side of the control, event and data connections at
  the same time and reads until the device closes them. A socket closed
  with unread data sends a reset, and the device can lose data that it has
  not read yet. TEARDOWN and the close take at most 1 s.
- When the MRP task ends with an error, it closes the open connections in
  the same way, but without TEARDOWN, after `closed` returns the reason.
  This takes at most 1 s.
- A connect that fails before the task starts closes the open connections
  in the same way, in at most 1 s, before it returns. MRP sends TEARDOWN
  first if pair verify is done. When a step stalls, the connections are
  dropped at once, so that the new try does not wait. A Companion connect
  that fails after the task started drops the client, as above; the close
  runs in the task, so the new try does not wait for it.
- A `Siri` holds a client clone, so the connection stays open while it
  exists.

## Now playing

- With MRP and Companion, MRP gives the base value. When both protocols
  name the same item, Companion sets the state, rate and position if it
  changed them last, and gives the artwork and whether subtitles are on.
  Companion reports state changes about 0.5 s sooner.
- After Home, when MRP has no title and Companion says that nothing
  plays, the merged value is empty.
- With Companion only, the merged value is the Companion data.
- When Companion closes, the merged value has MRP data only.
- When MRP closes, the merged value has Companion data only.
- The MRP task asks for the queue details when the item changes, because
  pushed items often lack languages, chapters and next items. It asks for
  the item when the active player has none: a new connection gets no item
  for a paused player in the background.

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
