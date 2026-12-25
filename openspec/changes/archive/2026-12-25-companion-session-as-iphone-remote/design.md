# Design

## Context

See proposal.md for the reason. This file compares the start, the envelope and the close of a
Companion connection with the iPhone remote, row by row, and says how each difference is removed.

### Sources and evidence

The iPhone side comes from a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore,
Rapport). The device side comes from a code read of tvOS 27.3.1 (AppleTV18,1, build 24K330:
rapportd, tvremoted). No capture of an iPhone exists. A probe on a real Apple TV with tvOS 27.3
(2026-12-24) sent some of the planned messages after a normal connect of the library and logged
the answers. It did not test the start order, `_btHP`, the new `_systemInfo` keys or `_sid`.

Each row of the tables below has an evidence level:

- `code`: read in the iOS code.
- `stand-in`: the code of rapportd of iOS was not read, because it could not be taken out of the
  firmware. The row comes from rapportd of tvOS 27.3.1, which is built from the same source and
  has the same client role.
- `capture`: seen in a message log of a real Apple TV.
- `device (tvOS 27.3, 2026-12-24)`: sent to a real Apple TV in the probe, and the answer was logged.
- `assumed`: not read. The row says what is assumed.

Three facts hold for both tables:

- Release iOS uses the legacy names (`_touchStart`, `_tiStart`) only while the feature flag
  `TVRemoteCore/InputEvents` is off. The flag is not in the feature flag file of iOS 27.3.1, so
  it is assumed to be off. ratv keeps the legacy names.
- The iPhone sends every `Fetch` message as a request, with an empty dictionary when it has no
  content. ratv does the same today.
- The order of the keys inside a message cannot be proven from code. It needs a capture of an
  iPhone.

### Current State Analysis

Measured against commit `3be1bcb`. Short names: `message.rs` is
`crates/ratv-companion/src/message.rs`, `client.rs` is `crates/ratv/src/companion/client.rs`,
`siri.rs` is `crates/ratv/src/companion/siri.rs`, `companion_device.rs` is
`crates/ratv/tests/support/companion_device.rs`, `companion.rs` is
`crates/ratv/tests/companion.rs`.

Counts today:

- The connect sends 10 start messages in one `tokio::join!` (`client.rs:547`). One of the 10 is
  an `_interest` event that holds 6 event names (`client.rs:557`).
- `close` sends 1 message, `_sessionStop` (`client.rs:1646`). The drop of the last clone queues
  the same message (`client.rs:118`).
- `_systemInfo` has 10 keys (`message.rs:183`).
- The task answers 1 kind of device request, `_siriEndpoint` (`client.rs:2023`). Each other
  request is logged and not answered (`client.rs:2032`).
- The fake device builds an error answer in one function (`companion_device.rs:364`) with 10
  callers. Four of them send `_ec` -6714 (`companion_device.rs:443`, `:629`, `:680`, `:702`).
- `fuzz/Cargo.toml` has 12 fuzz targets. `companion` calls the Companion message readers
  (`fuzz/fuzz_targets/companion.rs:91`).

#### Start and envelope

| # | iPhone | ratv at `3be1bcb` | Evidence | This change |
|---|--------|-------------------|----------|-------------|
| S1 | Start order: `_systemInfo`; `_sessionStart`; `TVRCSessionStart`; then, without a wait: `MediaControlStatus` registration and `FetchMediaControlStatus`; `SiriStatus` registration and `FetchSiriStatus`; `FetchAttentionState`, then the `TVSystemStatus` registration; `FetchSiriRemoteInfo` and the `PushSiriRemoteInfo` registration; `SupportedActions` registration and `FetchSupportedActionsEvent`; `NowPlayingInfo` registration and `FetchCurrentNowPlayingInfoEvent`; `TopShelfItems` registration and `FetchCurrentTopShelfItemsEvent`. The order is read from the code flow, not from a capture | `_systemInfo`, `_touchStart`, `_sessionStart`, `TVRCSessionStart`, `_tiStart`, `_interest`, `FetchAttentionState`, `FetchSupportedActionsEvent`, `FetchCurrentNowPlayingInfoEvent`, `FetchSiriStatus`, with no wait between them (`client.rs:547`) | code; stand-in for `_sessionStart`; not read: whether the iPhone waits for the `_sessionStart` answer before it sends `TVRCSessionStart` | iPhone order (D1); kept differences in D2 |
| S2 | `_touchStart` and then `_tiStart` are sent when `TVRCSessionStart` is answered | sent with the others | code | wait for the answer (D1) |
| S3 | `_interest` is an event with `_regEvents` holding one event name. One message per event | one event with 6 names (`client.rs:557`, `message.rs:720`) | stand-in; device (tvOS 27.3, 2026-12-24): one event per name is accepted, and the `_iMC` flags event came right after the one-name `_iMC` event. The probe sent them after the 6-name event of the connect | one per event (D2) |
| S4 | Registered: `MediaControlStatus`, `SiriStatus` (not when the link type is 3), `TVSystemStatus`, `PushSiriRemoteInfo`, `SupportedActions`, `NowPlayingInfo`, `TopShelfItems`. `_iMC` only when `FetchMediaControlStatus` fails. No `SystemStatus`, no `_siriEndpoint` | `_iMC`, `SystemStatus`, `TVSystemStatus`, `_siriEndpoint`, `SupportedActions`, `NowPlayingInfo` (`client.rs:557`); `refresh` registers `_iMC` again (`client.rs:1365`) | code | `SiriStatus` added, `_siriEndpoint` removed (D2) |
| S5 | `FetchAttentionState` is sent before the `TVSystemStatus` registration | after it (`client.rs:569`) | code | before (D1) |
| S6 | A request has `_c`, `_i`, `_t` 2, `_x` and `_btHP`. `_btHP` is always there, and false on this link. An event has no `_btHP`. A device sends `_btHP` false in its own requests | no `_btHP` (`message.rs:56`) | code; capture for the device; `_btHP` on `_systemInfo` is assumed (the same request builder is assumed) | `_btHP` false on requests (D3) |
| S7 | `_x` is a 32-bit counter. It starts at 4 random bytes. Each request and event adds 1, and 0 is skipped | starts at a random 16-bit value (`client.rs:510`); adds 1 and wraps to 0 (`client.rs:622`) | code; capture for a device value above 16 bits | 32-bit start, 0 skipped (D3) |
| S8 | `_systemInfo`: up to 35 keys. Each is sent only when it has a value, and only above a trust level that depends on status flags whose meaning was not read. `_sv` is the text "715.2". `_idsID` is text. `_clSrv` is the service type of the client, "com.apple.tvremoteservices" | 10 fixed keys; `_sv` "170.18" (`message.rs:191`); `_idsID` as data (`message.rs:188`) | code for the values; assumed: that the iPhone sends `_clSrv` (it needs trust level 1 or higher, and the level of the iPhone toward the device was not read) and that it sends `_idsID` (its condition was not read) | `_sv`, `_idsID`, `_clSrv` (D3); the rest stays |
| S9 | `_sessionStart` content: `_srvT`, `_sid` from a counter of the daemon that adds 1 and skips 0, `_btHP` as a boolean | `_srvT`, `_sid` random 32-bit, no `_btHP` (`message.rs:205`, `client.rs:523`) | stand-in | counter and `_btHP` (D3) |
| S10 | A request with no handler gets a response with `_ec` 58822, `_ed` "RPErrorDomain", an empty `_c`, `_rT` with the time in ms, no `_em`, no `_i` | only `_siriEndpoint` gets this answer (`client.rs:2023`); other requests get none (`client.rs:2032`) | stand-in; device (tvOS 27.3, 2026-12-24) for the form of the answer: `_x`, `_rT` 0, `_ec` 58822, `_ed` "RPErrorDomain", an empty `_c`, `_t` 3, no `_em`, no `_i` | answer every unknown request (D4) |

Rows with no difference, not listed: the content of `TVRCSessionStart` (`ProtocolVersionKey`
"1.2"), `_touchStart`, `_tiStart` and the `Fetch` requests; the event envelope; the frame type.

#### Close

| # | iPhone | ratv at `3be1bcb` | Evidence | This change |
|---|--------|-------------------|----------|-------------|
| C1 | Request `TVRCSessionStop` with an empty dictionary, sent one time | not sent | code; device (tvOS 27.3, 2026-12-24): answered with an empty content | sent (D5) |
| C2 | One `_interest` event with `_deregEvents` and one name, for `SupportedActions`, `NowPlayingInfo`, `TopShelfItems`, `SiriStatus`, `MediaControlStatus` and `PushSiriRemoteInfo`. None for `TVSystemStatus`: the code removes a request handler there, not the event | no message | code; stand-in for the message; device (tvOS 27.3, 2026-12-24): one `_deregEvents` name per event is accepted; not read: the rule "last owner of the registration" that decides whether the message is sent | one per registered event that the iPhone removes (D5) |
| C3 | Request `_tiStop` with an empty dictionary, when the text session started | sent before each text call, not at close (`client.rs:1483`) | code; device (tvOS 27.3, 2026-12-24): `_tiStop` with an empty dictionary is answered with an empty content; assumed: the condition | also sent at close (D5) |
| C4 | Request `_touchStop` with `_i`, the id from the `_touchStart` answer (`_i` in its content, `_c`), when the id is known | `TouchStop` exists with empty content (`message.rs:774`) and is never sent; the `_touchStart` answer is not read | code; device (tvOS 27.3, 2026-12-24): the `_touchStart` answer has `_i` in its content (`_c`), and `_touchStop` with this `_i` is answered with an empty content; assumed: the condition | sent with `_i` (D5) |
| C5 | `TVRCSessionStop` and the deregistrations of `SupportedActions`, `NowPlayingInfo`, `TopShelfItems` and `SiriStatus` are sent first. Then one group runs with a limit of 2 s: the `MediaControlStatus` deregistration, `_tiStop` and `_touchStop`. Then the link client is closed, which sends `_sessionStop` | `close` sends only `_sessionStop` (`client.rs:1646`); the drop queues it (`client.rs:118`) | code; stand-in for `_sessionStop`; not read: whether the iPhone waits for the `TVRCSessionStop` answer | D5 |
| C6 | `_sessionStop` content: `_sid` (own id, and the id of the device shifted left by 32 bits) and `_btHP` as an integer. No `_srvT` | `_srvT` and `_sid` (`message.rs:237`, `message.rs:242`) | stand-in for the keys and the integer type; assumed: the value 0 of `_btHP` (the code shows only the type) | iPhone form (D5) |

Not read: how the iPhone closes the TCP connection after `_sessionStop`. ratv keeps its clean
close (ADR 0009).

#### The fake device

- The fake Companion device answers a request that it models as "no handler" or as a plain
  refusal with `_ec` -6714 and an `_em` text (`companion_device.rs:443`, `:629`, `:680`,
  `:702`). A real device answers a request without a handler with `_ec` 58822, `_ed`
  "RPErrorDomain", `_rT` 0, an empty `_c`, no `_em` and no `_i` (seen in the probe on tvOS 27.3, 2026-12-24).
- Its own answers have `_i` (`companion_device.rs:355`); a real device sends none (seen in the probe on tvOS 27.3, 2026-12-24).
- It checks one `_interest` message with `_siriEndpoint` and `_iMC` in it
  (`companion_device.rs:866`, `:874`, `:883`).
- It answers `_touchStart` with an empty content (`companion_device.rs:632`), and it fails a test
  on a request that it does not know (`companion_device.rs:846`), for example `TVRCSessionStop`.
- It checks the answer to `_siriEndpoint` only for the transaction id 2
  (`companion_device.rs:805`).

#### The outbox and the answer to `_siriEndpoint`

The answer to `_siriEndpoint` is queued with the release flag (`client.rs:2023`), so it skips the
outbox size limit (`client.rs:274`). `siri-voice-input` says so. No test checks it: the tests
that fill the outbox (`companion.rs:2944`) send no `_siriEndpoint`.

#### The Menu key and `_siriStop`

`siri-voice-input`, "Dropping a Siri releases it", says that no `_siriStop` is queued when the
start was not sent. The code:

- `start_siri` marks a `_siriStop` as owed right after `_siriStart` is queued (`siri.rs:194`).
- A Menu key down takes the owed stop and queues `_siriStop`, without a check whether
  `_siriStart` was sent (`client.rs:826`).
- The `Siri` takes the owed stop and sends none when it reads that the start was not sent
  (`siri.rs:456`). It reads this in `send`, `push_pcm` and `finish`, not in its drop
  (`siri.rs:647`).

So a Menu key down before that read sends `_siriStop`, also when `_siriStart` is still in the
outbox and is removed later. The rustdoc of `Siri::finish`, of `Error::is_not_sent` and of the
field say this. The spec does not.

## Goals / Non-Goals

**Goals:**

- At connect and at close, ratv sends the messages of the tables, in that order and with those
  fields, except the kept differences that D1 to D5 name.
- A device with an older tvOS version still connects and closes.
- Every new wait and message has a limit.
- A request, an event and the read of an event allocate no more than today.

**Non-Goals:**

- The non-goals of proposal.md.
- The trust level and the flag values of `_systemInfo` (row S8).
- A use of the touch id other than for `_touchStop`.
- A change to when the text calls send `_tiStop` and `_tiStart`.

## Decisions

The maintainer decided on 2026-12-24 to follow the iPhone remote in the start, the envelope and
the close (ADR 0045), and decided the points that the code read left open. This file has no open
point.

### D1. The start follows the order of the iPhone

The connect queues these messages in this order with no wait between them:

1. `_systemInfo`
2. `_sessionStart`
3. `TVRCSessionStart`
4. `_interest` for `_iMC`
5. `_interest` for `SiriStatus`, then `FetchSiriStatus`
6. `FetchAttentionState`, then `_interest` for `TVSystemStatus`, then `_interest` for
   `SystemStatus`
7. `_interest` for `SupportedActions`, then `FetchSupportedActionsEvent`
8. `_interest` for `NowPlayingInfo`, then `FetchCurrentNowPlayingInfoEvent`

When `TVRCSessionStart` is answered, also with an error, the connect queues `_touchStart` and
then `_tiStart`. `TVRCSessionStart` (step 3) stays before the `Fetch` requests, which tvOS 26
needs.

- All start messages share one deadline: the connect step limit, counted from step 1. The
  connect returns when every request was answered or the deadline passed. Today each request
  has the same limit from the same start (`client.rs:548`), so the connect does not take longer.
- When `TVRCSessionStart` has no answer at the deadline, `_touchStart` and `_tiStart` are queued
  then, and the connect returns without a wait for them. An older device that does not know
  `TVRCSessionStart` still gets its touch session. The iPhone remote waits for the answer
  before it sends them. To send them at the deadline, and after an error answer, is a kept
  difference (ADR 0045).
- An answer to `_touchStart` or `_tiStart` that comes after the connect returned is dropped, as
  any response that no request waits for (`companion-connection`). The connection then has no
  touch id and counts the text session of the connect as not started (D5).
- Required, as today: `_systemInfo` and `_sessionStart`. All other start requests are optional
  and are logged at `debug` when they fail.
- Code rule, as today: the connect also fails when an `_interest` event cannot be queued. This
  happens only when the connection is closed, and then a required step fails too. So no test
  can produce this case alone, and the spec has no rule for it.
- A start request that fails or has no answer does not count as a silent timeout, as today.

Edge cases:

| Case | Result |
|------|--------|
| The device answers `TVRCSessionStart` with an error | `_touchStart` and `_tiStart` are sent; the connect works |
| The device never answers `TVRCSessionStart` | `_touchStart` and `_tiStart` are queued at the deadline; the connect returns at the deadline |
| `_touchStart` or `_tiStart` cannot be queued at the deadline (the connection closed) | logged at `debug`; the result of the connect comes from the required steps |
| The connection closes during the start | the connect fails with the error of today (`client.rs:605`) |
| The future of `connect` is dropped | as today: the connection closes as when the client is dropped (`connection-lifecycle`) |
| Two connects at the same time | each has its own connection, transaction counter and session id |

### D2. Each registration is its own `_interest` event

One event per name, with the name as the only entry of `_regEvents`. The connect registers
`_iMC`, `SiriStatus`, `TVSystemStatus`, `SystemStatus`, `SupportedActions` and `NowPlayingInfo`,
at the places of D1. `refresh` registers `_iMC` again with one event, as today (`client.rs:1365`).

Differences from the iPhone that are kept (ADR 0045 asks each change to name them):

- **`_siriEndpoint` is not registered.** It is a request, not an event, and the iPhone does not
  register it. Neither the code nor a message log shows whether the device sends it without the
  registration; the device test checks it. The maintainer decided: the registration stays out,
  also when the device then stops sending the request. In that case `Event::SiriEndpoint` is
  never sent, which is what the iPhone gets, and the docs of `Siri::finish` change (tasks.md
  7.4). The library still answers the request and still sends `Event::SiriEndpoint` when it
  comes. The Siri hold does not depend on it.
- **`SystemStatus` stays registered.** The iPhone registers only `TVSystemStatus`. The
  maintainer decided to keep the messages that only ratv sends. It is registered right after
  `TVSystemStatus`.
- **`_iMC` stays registered, in place of `MediaControlStatus` and `FetchMediaControlStatus`.**
  The iPhone registers `_iMC` only when `FetchMediaControlStatus` fails. The library has no
  code for the other media control messages, and this change adds none. The flags work as
  today.
- **The Siri Remote and Top Shelf messages are not sent** (`FetchSiriRemoteInfo`,
  `PushSiriRemoteInfo`, `FetchCurrentTopShelfItemsEvent`, `TopShelfItems`). They belong to
  features that the library does not have (ADR 0018), and the device would send data, maybe
  with images, that the library drops. Decided by the maintainer.
- **`SiriStatus` is always registered.** The iPhone skips it for link type 3; the meaning of
  that type was not read, and it is assumed not to be a network link.

Alternatives: keep one `_interest` message with all names, or drop the `SystemStatus`
registration as the iPhone does. The first is what the code read shows as a difference. The
second removes a message that only ratv sends, which the maintainer decided against.

### D3. The envelope, `_systemInfo` and `_sessionStart`

**Envelope.**

- `message::encode` writes `_btHP` false after `_c` for a request. Not for an event and not for
  a response. The header fields of a message (`Outgoing::header`) follow it.
- The transaction id starts at `rng::u32()`. The step to the next id skips 0, at the start and
  when the counter wraps. Every place that takes an id uses the same step: `next_xid`
  (`client.rs:621`) and the drop of the last clone (`client.rs:115`).

**`_systemInfo`.** Three changes. The code shows the value of each. That the iPhone sends
`_clSrv` and `_idsID` on this link is assumed (row S8):

- `_sv` is "715.2".
- `_idsID` is text: the pairing identifier of the credentials as a string. When that identifier
  is not valid UTF-8, it is sent as data, as today.
- New `_clSrv` with "com.apple.tvremoteservices".

These keys stay as they are, because the real value of the iPhone is not known: `_bf` 0,
`_cf` 512, `_clFl` 128, `_sf` 256, `_i`, `_pubID`, `model` and `name`. These keys of the iPhone
are not added, for the same reason: `_dCapF`, `_spID`, `_osV`, `_actLvl`, `_accID`, `_aaltDSID`
and the HomeKit, media system and app keys.

**`_sessionStart`.** `_sid` comes from a counter of the process that starts at 1, adds 1 for each
connect and skips 0. The content also has `_btHP` false as a boolean. `session_id` still returns
the id of the device shifted left by 32 bits, plus the own id.

No fallback at run time: the library sends only the forms above and does not connect again with
the forms of `3be1bcb` when a device refuses one. A refused `_systemInfo` or `_sessionStart`
fails the connect, as today. The device test on the oldest tvOS version that is available decides:
a part that a device refuses is not shipped (ADR 0019).

Edge cases:

| Case | Result |
|------|--------|
| The transaction counter is at 4,294,967,295 | the next id is 1 |
| Two connects at the same time | each takes its own `_sid` from the counter; no two connects of a process share one until the counter wraps |
| The session counter wraps after 4,294,967,295 connects | the next `_sid` is 1 |
| A pairing identifier that is not valid UTF-8 | `_idsID` is data |

### D4. A request of the device that the library does not know gets the no-handler answer

The task answers each request that it does not know with the answer of a missing handler: the
`_x` of the request, `_rT` 0, `_ec` 58822, `_ed` "RPErrorDomain", an empty `_c`, no `_em`, no
`_i`. This is the answer that `_siriEndpoint` gets today. The message type `SiriEndpointReply`
is renamed to `NoHandlerReply` (decided by the maintainer), because it is used for every such
request. `_rT` stays 0; the iPhone writes the time in ms, which is 0 for an answer sent at once.

The outbox:

- The answer to `_siriEndpoint` skips the outbox size limit, as today (`client.rs:2023`,
  `siri-voice-input`).
- The answer to another request does not: when the outbox is over its limit, the answer is
  dropped and the case is logged at `debug`. So a device that sends many requests cannot grow
  the outbox.
- Both rules are tested with a unit test in `client.rs` that calls `dispatch` as
  `dispatch_allocations` does (`client.rs:2342`), with `outbox().buf` filled past `MAX_OUTBOX`.
  A test against the fake device cannot fix the order: the task does not read while it waits in
  a write, and when the write ends it can take the whole outbox before it reads the request. The
  run loop does not change.

Edge cases:

| Case | Result |
|------|--------|
| A request without `_x`, or with an `_x` that does not fit in 32 bits | no answer; logged at `debug` |
| The outbox is over its limit | the answer to `_siriEndpoint` is queued; the answer to another request is dropped |
| A request that comes after `close` was called | answered as before the call; the answer is sent with the rest of the outbox if the device reads |
| Many requests at once | one small answer each, in the order of the requests |
| A request with an identifier that the library knows only as an event, for example `NowPlayingInfo` sent as a request | it is a request that the library does not know: the no-handler answer, and no event |

`Event::parse` does not change: it still gives `Event::SiriEndpoint` for a `_siriEndpoint`
request, and the task still sends that event to the receivers of `events()`.

Alternative: keep the unknown requests without an answer. Rejected: the iPhone answers, and the
device may wait for the answer (`client.rs:2031`).

### D5. The close follows the iPhone

`close` queues these messages in this order with no wait between them. Each skips the outbox
size limit:

1. `TVRCSessionStop`, a request with an empty dictionary.
2. One `_interest` event with one name in `_deregEvents`, for `SupportedActions`,
   `NowPlayingInfo`, `SiriStatus` and `_iMC`, in this order. This is the order of the iPhone
   (row C5), with `_iMC` in the place of its media control event. That the iPhone removes
   `_iMC` in this place is assumed: its legacy media control session was not read.
3. `_tiStop`, when the text session is started. The state is the result of the newest
   `_tiStart` that finished, at connect or in a text call (`client.rs:1483`): started only
   with an answer without an error in time. An error answer, no answer in time and a
   `_tiStart` that was not sent give "not started". A `_tiStart` whose future was dropped
   before it finished leaves the state as it was.
4. `_touchStop` with `_i`, when the `_touchStart` answer came in time and had an id.

Then it waits for the answers to the three requests, at most 2 s and at most `timeout`. Then it
sends `_sessionStop` with `_sid` (the combined id, as today) and `_btHP` as the integer 0 (not
a boolean, which the other messages use), and without `_srvT`, and waits for its answer.

No `_interest` event removes `TVSystemStatus`: the iPhone sends none (row C2). None removes
`SystemStatus` either: the iPhone has no such registration, and the two events carry the same
state, so they are handled the same way. The connection closes right after.

The 2 s of the iPhone cover only its group of row C5. Whether it waits for the
`TVRCSessionStop` answer was not read. The library uses one wait of 2 s for all three requests,
so a close is not slower than a close of the iPhone.

- One deadline holds for the whole close: `timeout` from the call. When the first wait used all
  of it, `_sessionStop` is queued without a wait. So `close` returns within the same limits as
  today (`connection-lifecycle`).
- An error answer, no answer and a closed connection are ignored for all of these messages, as
  for `_sessionStop` today (`client.rs:1650`). None of them counts as a silent timeout.
- A request that is still in the outbox at its limit is not lost: it stays queued, or is queued
  again, before `_sessionStop`, with no wait for its answer. `_sessionStop` has this rule today
  (`client.rs:1654`).
- The close messages are queued one time for a connection. A `close` call that comes while
  another one runs sends nothing and returns `Ok` when the connection is closed. A flag behind
  the outbox lock says that the messages were queued; the drop of the last clone reads the same
  lock today (`client.rs:114`).
- The drop of the last clone queues all of them in the same order with no wait, `_sessionStop`
  last. The 1 s limit of the clean close does not change (ADR 0009).
- No close message without a session, as today for `_sessionStop` (`client.rs:114`): a connect
  that fails before the session started sends none. A connect that fails after the session
  started sends `TVRCSessionStop`, the four `_interest` events and `_sessionStop`, and
  `_tiStop` or `_touchStop` only when its condition holds. So when the device answered
  `_touchStart` with an `_i` and `_tiStart` without an error, it gets the full list:
  `TVRCSessionStop`, the four `_interest` events, `_tiStop`, `_touchStop`, `_sessionStop`.
  `TVRCSessionStop` is sent also when
  the device answered `TVRCSessionStart` with an error or not at all.
- A `close` future that is dropped, also during the first wait, queues at once each close
  message that is not queued yet, `_sessionStop` last, with no wait. The connection is then
  closed, as at `3be1bcb` (`client.rs:1643`). So a dropped `close` never leaves the session
  without `_sessionStop`.

At most 8 small messages skip the outbox limit at a close.

Edge cases:

| Case | Result |
|------|--------|
| `close` on a closed connection | `Ok` at once, nothing sent, as today (`client.rs:1636`) |
| Two `close` calls at the same time | one set of close messages; both return `Ok` after the close |
| The device answers no close message | `_sessionStop` after 2 s (or after `timeout`, if shorter); the whole close within `timeout`; no silent timeout |
| `timeout` under 2 s | the first wait ends at `timeout`; `_sessionStop` is queued without a wait |
| The outbox is full | every close message is queued |
| The device does not read | the close messages stay queued; `close` returns within the limits of today |
| The connection closes during a wait | `Ok`, as today |
| The `_touchStart` answer had no `_i`, or an `_i` that is not a number | no `_touchStop` |
| A text call runs while `close` is called | `_tiStop` follows the state at the call of `close`; the device answers `_tiStop` in each state |
| The `_tiStart` of a text call gets no answer in time, after a good `_tiStart` at connect | not started: no `_tiStop`. A device that answers late keeps its text session until the connection closes, as for a late answer at connect |
| The future of a text call is dropped before its `_tiStart` finished | the state stays as it was |
| A `Siri` or a `ButtonHold` holds a clone | as today: the drop of the other clones does not close the connection |

Alternative: send `_sessionStop` at once and the other messages without a wait for their
answers. Rejected: the iPhone waits, and the device may need the answers before the session
ends.

### D6. The fake device answers as a real device

- A new helper builds the no-handler answer of a real device: `_x`, `_t` 3, `_rT` 0, `_ec`
  58822, `_ed` "RPErrorDomain", an empty `_c`, no `_em`, no `_i`. The four callers that send
  `_ec` -6714 use it (`companion_device.rs:443`, `:629`, `:680`, `:702`). They model a missing
  handler or a plain refusal, and no test reads their code or text.
- The six other callers keep their code and text, because each sets a named error on purpose:
  -6727 with "App not found", which a test reads (`companion.rs:236`); -6705 for the Siri and
  key refusals, whose code the Siri tests read (`companion.rs:2967`); and 58809 with "Session
  not found" for a session that is gone.
- `response` sends no `_i`.
- The fake device follows the new sequence: it records the order of the start messages and each
  `_interest` event, records whether each request and event had `_btHP`, answers `_touchStart`
  with an `_i` in the content, answers `TVRCSessionStop` and `_touchStop`, and can send a
  request on its own.

Tests, fake devices and fuzz targets meet the same rules as library code.

### D7. The Siri spec names the Menu case

The requirement "Dropping a Siri releases it" gets one sentence and two scenarios for the case
of "The Menu key and `_siriStop`" above. The requirement "A Menu key ends the Companion Siri
session" gets the other side of the same case: its condition now leaves out a `Siri` that has
read that the start was not sent. Then the Menu key sends no `_siriStop` and `ended` stays
false, as the code does (`siri.rs:456`, `client.rs:826`). The code and the rustdoc agree, so no
code changes.
A test is added for each of the two scenarios if none covers it (tasks.md 6.2 and 6.3).

## Order

This change is the first of the changes that make the Companion connection follow the iPhone
remote. No earlier change modifies a requirement of its deltas, and the deltas are written
against the living specs of commit `3be1bcb`. Task 1.1 checks this again before
the code work starts.

Requirements of this change that describe only the session part of a wider subject:

- `companion-connection`: "Only some start steps are required", "The start messages follow the
  order of the iPhone remote", "Each event registration is its own message", "Close sends the
  stop messages of the iPhone remote", "The registrations are removed in the order of the
  iPhone remote", "The close knows whether the text session is started".
- `connection-lifecycle`: "The session stop skips the outbox limit".

## Public API

`ratv`: no signature changes. `connect` and `close` send more messages. `Event::SiriEndpoint`
stays; it is sent only when the device sends the request (D2).

`ratv-companion` (`ratv_companion::message`):

```rust
/// `TVRCSessionStop`: a request with an empty dictionary.
pub struct TvRemoteSessionStop;                            // new

/// `_touchStop`. `id` is the `_i` of the `_touchStart` answer.
pub struct TouchStop { pub id: i64 }                       // BREAKING: the field is new

/// Reads the touch id (`_i` in the content) from a `_touchStart` answer. `None` without a number.
pub fn touch_start_response(msg: &Message<'_>) -> Option<i64>; // new

/// The answer to a request that has no handler. Use the xid of the request.
pub struct NoHandlerReply;                                 // BREAKING: renames `SiriEndpointReply`
```

```rust
use ratv_companion::message::{self, Message, NoHandlerReply, TouchStop};

// Answer a request of the device that has no handler.
let mut out = Vec::new();
message::encode(&NoHandlerReply, request_xid, &mut out);

// Stop the touch session with the id of the `_touchStart` answer.
if let Some(id) = message::touch_start_response(&Message::decode(&answer)?) {
    message::encode(&TouchStop { id }, xid, &mut out);
}
```

Without a new signature: `encode` writes `_btHP` false for requests; `SystemInfo` writes `_sv`
"715.2", `_clSrv` and `_idsID` as text or data; `SessionStart` writes `_btHP` in its content;
`SessionStop` writes `_sid` and `_btHP` 0 and no `_srvT`. `Interest` stays; the client sends it
with one name. `NoHandlerReply` is a response, so its `ID` is not written.

The message structs of `ratv-companion` mirror the wire (ADR 0040), so they are not
non-exhaustive, and a new field is a breaking change of that crate.

## Bounds

- Connect: one deadline for all start messages, the connect step limit. At most 15 start
  messages (9 requests and 6 events). At the deadline the connect returns; `_touchStart` and
  `_tiStart` are then queued without a wait.
- Close: one deadline, `timeout`. The first wait is at most 2 s. At most 8 messages skip the
  outbox limit, and they are queued one time for a connection.
- Answers to requests of the device: one small message each. The answer to a request that the
  library does not know is dropped when the outbox is over 1 MiB. The answer to
  `_siriEndpoint` skips that limit, as today; a device that sends many of them and does not
  read is closed by the write limit (`connection-lifecycle`).
- Transaction id and session id: 32-bit counters that skip 0 and wrap.
- Touch id: one number for a connection.

## Hot paths

- A key or media request: `_btHP` adds two values (7 bytes) to each request and no allocation.
  The step of the transaction id that skips 0 adds no allocation.
- The read of an event (`dispatch`): not changed. `dispatch_allocations` (`client.rs:2342`)
  still passes.
- An answer to a device request is encoded into the outbox buffer, as the `_siriEndpoint`
  answer today. It is not a hot path: no capture shows another request from a device.
- The Siri audio events have no `_btHP`. The allocation tests of the Siri send
  (`companion.rs:3977`, `companion.rs:4046`) still pass.

No new allocation test: this change adds no call on a hot path.

## Risks / Trade-offs

Failure Mode Analysis (the connection, shutdown, the wire messages, the public API of
`ratv-companion`, hot paths):

- [The device acts in another way with the new start order, for example it does not answer a
  `Fetch` that comes before the `TVRCSessionStart` answer] → `TVRCSessionStart` is still queued
  before them, as today. Device test on tvOS 27.3 or later and on the oldest tvOS version that is
  available.
- [A power change between `FetchAttentionState` and the `TVSystemStatus` registration is
  missed] → Both are queued with no wait, so the device reads them one after the other. The
  iPhone has the same order.
- [The device does not send `_siriEndpoint` without the registration] → Decided: the
  registration stays out (D2). The device test logs the result, and the docs change then
  (tasks.md 7.4). The Siri hold does not depend on the request.
- [`_touchStart` after the `TVRCSessionStart` answer comes too late for a touch call right after
  connect] → The connect waits for the `_touchStart` answer within its deadline, as today.
  When the deadline passes first, `_touchStart` is queued before the connect returns, so it is
  in the outbox before any touch event.
- [`_clSrv` or `_idsID` as text changes what the device does] → Device test of the connect; each
  of the three `_systemInfo` changes can be removed alone.
- [The device treats a client with `_sv` "715.2" in another way than one with "170.18", for
  example it sends other events or expects other names] → The device test connects with both
  values and compares the events and the answers, on tvOS 27.3 or later and on the oldest tvOS
  version that is available (tasks.md 7.3). `_sv` can be put back alone.
- [`_btHP` on a request breaks an older tvOS] → Device test on the oldest tvOS version that is
  available. The devices send it themselves.
- [A transaction id above 16 bits breaks a reader] → The devices send such ids themselves.
- [A second connect of the process sends a small `_sid` that the device has seen before] → The
  iPhone sends small counting numbers too. Device test: close, and connect again at once.
- [An answer to an unknown request makes the device act in another way than no answer] → It is
  the answer of the iPhone. No capture shows a device request other than `_siriEndpoint`.
- [A device floods the client with unknown requests] → Each answer is small and is dropped when
  the outbox is full; unit test in tasks.md 4.3.
- [A device with an older tvOS refuses `_systemInfo` or `_sessionStart` in the new form] → No
  fallback at run time (D3). The device test on the oldest tvOS version that is available finds it,
  and the refused part is then not shipped.
- [A close is slower] → The close messages are queued together and share the deadline of
  today. A device that answers nothing delays `_sessionStop` by at most 2 s, inside `timeout`.
- [A close message makes the device log an error, or `TVRCSessionStop` ends more than this
  session] → Device test: close, connect again at once, and use the remote.
- [`_tiStop` at close is sent while a text call restarts the text session] → The device answers
  `_tiStop` in each state, and the connection closes right after.
- [A `close` future is dropped during the wait and the session is never stopped] → The drop
  queues `_sessionStop` at once and closes the connection (D5); test in tasks.md 5.2.
- [Two `close` calls send the close messages two times] → They are queued one time (D5); test
  in tasks.md 5.2.
- [`TouchStop` and `SiriEndpointReply` break callers of `ratv-companion`] → `CHANGELOG.md` marks
  both **BREAKING** for that crate.
- [The fake device differs from a real device] → It is changed to the real forms (tasks.md
  phase 3).

Trade-off: the source is a code read of one iOS version. A row marked `stand-in` or `assumed` can
be wrong. The device test is the check, and a part that fails is not shipped (ADR 0019).

## Migration Plan

Verification target: unit tests in `ratv-companion` and `ratv`; tests against the fake Companion
device in `crates/ratv/tests`; the fuzz target `companion`; the existing allocation tests named
under "Hot paths"; a test with a real Apple TV. Built with the feature sets of the project
context; the code needs `companion`.

The test with a real Apple TV is the last task before the commit. It is one run of a guided
script that sends the commands itself and logs each one with its time; the maintainer starts
each run and acts by hand only where no command can do it. It runs on tvOS 27.3 or later and on
the oldest tvOS version that is available:

| Check | What to watch |
|-------|---------------|
| Connect | each start request is answered; the log shows the order of D1 |
| Events | power events for sleep, wake and the screensaver; now playing, screen, Siri status and media control flag events arrive |
| `_sv` | one connect with "170.18" (a local edit that is not committed) and one with "715.2", with the same actions; the events and answers are the same |
| Siri hold | whether `_siriEndpoint` still comes without its registration |
| Close | each close request is answered; connect again at once; keys, touch and text work on the new connection |

The pull request names the Apple TV model and the tvOS version of each run.

### Device test results

Two runs of `crates/ratv/examples/session_probe.rs` on 2026-12-25, on an Apple TV 4K
(AppleTV18,1) with tvOS 27.3. The maintainer decided to test only this device; the check on the
oldest tvOS version that is available is not done.

| Check | Result |
|-------|--------|
| Connect | each start request is answered within about 20 ms; the log shows the order of D1, and `_touchStart` and `_tiStart` come after the `TVRCSessionStart` answer |
| Events | power events for sleep, wake and the screensaver arrive; now playing, screen and media control flag events arrive. A `SiriStatus` event was not seen, as the Siri setting did not change |
| `_sv` | runs with "170.18" (a local edit, not committed) and "715.2" give the same answers and the same results of each step; only the events of the last step differ, which follow what was on the screen |
| Siri hold | the Siri layer opens and Siri answers; `_siriEndpoint` still comes without its registration, so the docs of tasks.md 7.4 do not change |
| Close | `TVRCSessionStop`, `_tiStop`, `_touchStop` and `_sessionStop` are each answered; the close takes under 70 ms; a new connection right after it works, and keys, touch and text work on it |

The device also sends `TopShelfItems` and `MediaControlStatus` events, which the library does not
register. The library does not read them.

No part failed, so no part is taken out (ADR 0019).

Rollback: revert the commit. No stored data changes. Callers of `ratv-companion` that moved to
`NoHandlerReply` or to `TouchStop { id }` must move back.

## Open Questions

None.
