# Design

## Context

See proposal.md for the reason. This file compares the media control of ratv over Companion with
the iPhone remote, and says how the difference is removed.

Two names are used in this file and in the specs. The **status form** is the form with
`FetchMediaControlStatus`, `MediaControlStatus` and `MediaControlCommand`. The **legacy form** is
the form with `_mcc` and `_iMC`.

### Sources and evidence

The iPhone side comes from a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore,
Rapport). The device side comes from a code read of tvOS 27.3.1 (AppleTV18,1, build 24K330:
rapportd, tvremoted). No capture of an iPhone exists. A probe on a real Apple TV with tvOS 27.3
on 2026-12-24 sent `FetchMediaControlStatus` and `MediaControlCommand` 1, 2 and 5 as extra
messages on connections of the library of today, and logged the answers and events. The device
check of this change ran on the same device on 2026-12-26, with the code of this change
("Device check" below).

Each row of the table below has an evidence level:

- `code`: read in the iOS code.
- `capture`: seen in a message log of a real Apple TV.
- `device (tvOS 27.3, 2026-12-24)`: seen in the probe.
- `device (tvOS 27.3, 2026-12-26)`: seen in the device check.
- `assumed`: not read. The row says what is assumed.

Media control uses the names of the status form without a feature flag. That differs from keys,
touch and text input, where release iOS still uses the legacy names.

### Current State Analysis

Measured against commit `5f2705f`. Short names: `message.rs` is
`crates/ratv-companion/src/message.rs`, `client.rs` is `crates/ratv/src/companion/client.rs`,
`apple_tv.rs` is `crates/ratv/src/apple_tv.rs`, `companion_device.rs` is
`crates/ratv/tests/support/companion_device.rs`.

Counts today:

- The connect queues 18 start messages, 9 requests and 9 `_interest` events, and waits for
  the answers in one `tokio::join!` (`client.rs:1339`). One `_interest` event registers `_iMC`,
  right after `TVRCSessionStart` (`client.rs:1317`). The connect sends no
  `FetchMediaControlStatus`, and it does not register `MediaControlStatus`.
- The close removes 7 registrations: the 4 of `DEREGISTERED`, with `_iMC` last
  (`client.rs:78`), and the 3 text events (`client.rs:579`).
- `MediaControl` has 12 commands with the codes 1 to 12 (`message.rs:391`, `message.rs:411`).
  It has one wire form: the request `_mcc` with `_vol` or `_skpS` (`message.rs:429`).
- 3 calls of `companion::Client` send a media control request: `media` (`client.rs:2506`),
  `volume` (`client.rs:2526`) and `set_volume` (`client.rs:2542`, through `media`).
- The flags have one source: `Event::parse` reads `_mcF` of an `_iMC` event
  (`message.rs:1107`), and `dispatch` stores them and sends `Event::MediaControl`
  (`client.rs:3353`). A `MediaControlStatus` event is dropped without a log line
  (`client.rs:3364`, `message.rs:742`).
- `refresh` registers `_iMC` again to make the device send the flags (`client.rs:2616`), and
  does not wait for them.
- The fake device answers `_mcc` (`companion_device.rs:1461`, `companion_device.rs:2029`) and
  answers an `_interest` event that registers `_iMC` with an `_iMC` event
  (`companion_device.rs:1866`). It fails a test with "unexpected request" for a request that
  it does not know (`companion_device.rs:1690`), so it does not know `FetchMediaControlStatus`
  or `MediaControlCommand`.
- The allocation test `dispatch_allocations` measures one `_iMC` event (`client.rs:3711`).
- The fuzz target `companion` calls `Event::parse` and `volume_response`
  (`fuzz/fuzz_targets/companion.rs:92`).

### The differences

| # | iPhone | ratv at `5f2705f` | Evidence | This change |
|---|--------|-------------------|----------|-------------|
| 1 | At start: registers `MediaControlStatus`, sends the request `FetchMediaControlStatus`, and reads the flags from its answer | registers `_iMC`; no fetch (`client.rs:1317`) | code; device (tvOS 27.3, 2026-12-24): the fetch with empty content is answered without an error, with the content `MediaControlFlags` as an integer and no other key; device (tvOS 27.3, 2026-12-26): the library connects in the status form, and `media_controls` has the flags when `connect` returns | sent (D1) |
| 2 | When the fetch fails: logs that the device does not support it, registers `_iMC` and uses the legacy session (`_mcc`) | always `_iMC` and `_mcc` | code | fallback (D1) |
| 3 | Command: request `MediaControlCommand` with the keys `MediaControlCommand` (integer), `MessageKeySkipSeconds` (double), `MessageKeyVolume` (double). Legacy: `_mcc`, `_skpS`, `_vol` | `_mcc` with `_skpS` or `_vol` (`message.rs:429`) | code; device (tvOS 27.3, 2026-12-24): commands 1 and 2 work (play, pause) and are answered with an empty content; device (tvOS 27.3, 2026-12-26): commands 1 to 4 and 7 to 11 have their effect, and command 12 is answered; commands 3 and 4 were tested in the Music app, because the TV app does not set their flags and ignores them in both forms; the 64-bit floats that ratv sends work for commands 6 and 7; assumed: the iPhone sends the doubles as 64-bit floats | status form first (D2) |
| 4 | Command numbers 1 to 12 are the same in both forms | 1 to 12 (`message.rs:411`) | code | no change |
| 5 | Flags: `MediaControlStatus` with the key `MediaControlFlags`, or `_iMC` with `_mcF`. The bits have the same meaning | `_iMC` with `_mcF` (`message.rs:1107`); a device with tvOS 27.2.1 sends `MediaControlStatus` with each `_iMC` | code; capture for the event; device (tvOS 27.3, 2026-12-24): the event content is `MediaControlFlags` as an integer, with the same value as the `_mcF` of the `_iMC` event that comes just before it (about 10 to 30 ms), also on a connection that did not register `MediaControlStatus`; the probe saw it only on connections that registered `_iMC`; no `MediaControlStatus` event comes right after its registration; device (tvOS 27.3, 2026-12-26): on a connection without the `_iMC` registration the event comes with each change of the flags, one event per change | read from the form in use (D3) |
| 6 | The volume commands 5 and 6 exist in the code, with the answer key `MessageKeyVolume` or `_vol`. The iPhone remote never calls them | `volume` sends 5 and reads `_vol`; `set_volume` sends 6 (`client.rs:2526`, `client.rs:2542`) | code; device (tvOS 27.3, 2026-12-24): command 5 is answered with `MessageKeyVolume` as a 32-bit float (0.5); device (tvOS 27.3, 2026-12-26): after command 6, command 5 answers the set value, in both forms; the output was a receiver with relative volume only, and the sound volume did not change in either form | kept; they follow the form (D2) |
| 7 | Command 13 and the caption setting (`MediaCaptionSetting`, `_mcs`); the request `ToggleCaptions` | not sent | code | not in this change (non-goal) |

A device with tvOS 27.3 answers `FetchMediaControlStatus` within a few milliseconds (device,
2026-12-24). Not known: whether older tvOS versions answer it. No older tvOS was at hand for the
device check, so no device ran the legacy form; the tests against the fake device cover it
("Device check" below). The same probe shows that tvOS 27.3 answers a request
without a handler at once with an error (code 58822, domain `RPErrorDomain`).

Not read: whether the registration of `MediaControlStatus` carries options on the wire. The
iPhone passes options to the registration call of Rapport; the code of that call was not read.
ratv sends the registration as a plain `_interest` event.

## Goals / Non-Goals

**Goals:**

- On a device that answers `FetchMediaControlStatus`, ratv sends the media control messages of
  the table, with those keys and types.
- A device that does not know the fetch gets the same media control commands and flags events
  as today after the connect. Two things differ: it also gets the `MediaControlStatus`
  registration and its removal, and its first flags can come after `connect` returned (D1).
- One change of the flags on the device gives one `Event::MediaControl`, in both forms.
- The read of a flags event allocates no more than today.

**Non-Goals:**

- The non-goals of proposal.md.
- A public way to read the form of a connection. No caller asked for it.
- A change of the form while the connection is open. The iPhone has none.
- A public call for `FetchMediaControlStatus` on `companion::Client`. `refresh` covers it.

## Order

This change is the fifth of a series that makes the Companion connection follow the iPhone
remote. Each change is implemented, reviewed, tested on a device and archived before the next
one starts. This change builds on `companion-session-as-iphone-remote` (the first of the series),
which owns the order of all start messages, the form of the `_interest` messages (one message
per event name), the set of registered events and the close sequence.

What `companion-session-as-iphone-remote` left for this change, and what this change does with
it:

| Point | After `companion-session-as-iphone-remote` | This change |
|-------|--------------------------------------------|-------------|
| The media control registration at connect | `_iMC`, in its own `_interest` event, right after `TVRCSessionStart`: the place where the iPhone registers its media control event | `MediaControlStatus` takes that place. `_iMC` is registered only in the legacy form, when the form is set (D1) |
| `FetchMediaControlStatus` | not sent | Sent right after the `MediaControlStatus` registration (D1) |
| The removal of the registrations at close | `SupportedActions`, `NowPlayingInfo`, `SiriStatus`, `_iMC`, then the three text events, one `_interest` event each | `MediaControlStatus` takes the place of `_iMC`. `_iMC` follows it when the form is the legacy form (D1) |
| Which start steps are required | Each event registration of the connect must be queued | The `MediaControlStatus` registration is one of them. The `_iMC` registration of the legacy form is optional (D1) |

These points were checked against the source at commit `5f2705f`.

The spec deltas of this change are written on the living specs at commit `5f2705f`: each
MODIFIED block is the living text with every living scenario, plus only the media control part.

| Capability | Requirement | Part of this change |
|------------|-------------|---------------------|
| `companion-connection` | Only some start steps are required | The `_iMC` registration of the legacy form is optional; `FetchMediaControlStatus` is an optional start request |
| `companion-connection` | The start messages follow the order of the iPhone remote | The `MediaControlStatus` registration and then `FetchMediaControlStatus` are in the place of the `_iMC` registration |
| `companion-connection` | Each event registration is its own message | `MediaControlStatus` is in the place of `_iMC` in the list of the connect |
| `companion-connection` | The registrations are removed in the order of the iPhone remote | `MediaControlStatus` is in the place of `_iMC`; `_iMC` follows it in the legacy form |
| `connection-lifecycle` | A Companion connect that fails at a start request closes in the background | The media control removals of that close follow the form, which is set when `connect` fails (D1, "Close") |
| `logging-and-privacy` | Some ignored Companion data is logged only at trace | The event of the form that is not in use |
| `apple-tv-handle` | Companion refresh checks the connection only with a fetch the device answers; Companion refresh returns with the now playing answer | The flags request of each form |

One ADDED requirement of `companion-connection`, "_iMC is registered only in the legacy form",
holds the rule and the counts of the legacy form, so no living requirement says that `_iMC` is
always registered.

Later changes do not change what this file says. `captions-toggle` adds command 13 and the
caption setting on top of the two forms.

## Decisions

The maintainer decided on 2026-12-24 to follow the iPhone remote in media control, to keep the
volume commands that only ratv sends, and to verify on a real Apple TV as the last step before
the commit. The maintainer also decided to accept that in the legacy form the first flags can
come after `connect` returned (D1, "The first flags in the legacy form"). The decisions below
say how.

### D1. The connect sets the media control form

The connect registers `MediaControlStatus` and then sends the request `FetchMediaControlStatus`
with an empty dictionary, after `TVRCSessionStart` and before the other `Fetch` requests. It is
one of the start requests: it is sent without a wait for other answers, its time limit is the
connect step limit, and its timeout does not count toward `max_silent_timeouts`, as for the
other start requests (`client.rs:1339`).

The result sets the media control form of the connection. The form is set one time and does not
change later:

- **Answered without an error: the status form.** The flags come from the answer and from each
  `MediaControlStatus` event. An `_iMC` event is ignored. An answer without `MediaControlFlags`
  also sets the status form; the flags then stay unknown until an event comes.
- **Answered with an error, not answered within the connect step limit, or not queued (full
  outbox): the legacy form.** The connect then queues an `_interest` event that registers
  `_iMC`, at once and not at the end of the connect. Commands go as `_mcc`, and the flags come
  from `_iMC`, as today. A `MediaControlStatus` event is ignored, as today. For an error
  answer this is what the iPhone does, and it is the path for older tvOS versions. For no
  answer the iPhone waits for the limit of its own request; the connect step limit is a kept
  difference.
- **The first flags in the legacy form can come after `connect` returned.** The `_iMC`
  registration is queued after the error answer to the fetch. By then the other start requests
  are on the wire, and a device answers them first. So `connect` can return before the `_iMC`
  event, and `media_controls` can be `None` right after `connect`. With no answer to the fetch
  the registration is queued at the connect step limit, and `connect` returns at once. The
  flags then come as an `Event::MediaControl`. At commit `3be1bcb` the flags are usually there
  when `connect` returns. Decided by the maintainer (2026-12-24): accept this and document it.
  A caller that needs the flags subscribes to `events()` and then reads `media_controls`.
  Alternative: the connect waits for the first `_iMC` event until the connect step limit.
  Not chosen: it makes the connect to a device without a player slower for no gain.
- **Any error answer gives the legacy form**, not only the error of a missing handler. The
  iPhone falls back on any error of the fetch.
- **Until the form is set**, a `MediaControlStatus` event and an `_iMC` event are ignored: they
  change no flags and send no `Event::MediaControl`. No flags are lost when the answer of the
  fetch has flags, or when the device sends an `_iMC` event after the legacy registration.
  When the answer has no flags, an event that came before it is lost, and `media_controls`
  stays `None` until the next event. A device with tvOS 27.3 sends flags in the answer (device,
  2026-12-24).
- **A late answer is dropped.** An answer to the fetch of the connect that comes after the
  connect step limit changes neither the form nor the flags. `apple-tv-handle` has the same
  rule for the other fetches of the connect: a late answer counts as no answer.
- **The `_iMC` registration is optional.** When it cannot be queued, the connect does not fail;
  the case is logged at `debug`. `media_controls` then stays `None` until a `refresh`
  registers `_iMC`. This rule and the rule for a fetch that cannot be queued are code rules
  without a test against the fake device: no test can fill the outbox during the connect,
  because no caller has the client yet (`client.rs:71`, `client.rs:864`).
- **The registration of `MediaControlStatus` stays in the legacy form.** The iPhone registers
  it before the fetch and the code read shows no removal after the fallback.
- **Close.** Where the close removes the event registrations, it removes `MediaControlStatus`
  after `SiriStatus`, as the iPhone does, and then `_iMC` when the form is the legacy form. The
  form alone decides: no extra value says whether a registration was queued. The form is set
  whenever `connect` returns after its start requests ran, also when one of them fails: the
  connect waits for each start request or the connect step limit, so the fetch was answered or
  reached the limit by then. So the close after a connect that failed with the fetch not
  answered removes `MediaControlStatus` and `_iMC`. The form is not set only when the future
  of `connect` was dropped before the fetch was answered or reached the limit. `_iMC` was
  then not registered, and the close removes no `_iMC`. When the session started, it still
  removes `MediaControlStatus` (`client.rs:579`).
  Each removal is queued as the other removals of the close are. Assumed: the legacy media
  control session of the iPhone was not read, so its removal of `_iMC` is not shown by code.
- **A new connection starts again.** The form belongs to one connection (ADR 0010). Nothing is
  kept for the next connect.

How the answer is read. The background task reads it, not the connect call, so the form and the
flags change in the order in which the device sent its messages. Without this, an event that
comes right after the answer could be handled before the answer and be ignored.

- The client keeps the transaction id of the one `FetchMediaControlStatus` that waits in one
  atomic value. The value 0 means that no fetch waits; transaction ids skip 0 after
  `companion-session-as-iphone-remote`. The client stores the id before it queues the request.
  When the request cannot be queued (`Error::QueueFull`, `Error::Closed`), it clears the kept
  id only if it is still its own id (a compare-and-swap), so the id of a newer fetch stays;
  an answer to an older fetch that still waited is then dropped. `dispatch` compares the
  id of each response with the kept id (one load, no allocation).
- On a match, at connect and in `refresh`, in this order:
  1. An answer without an error sets the status form with a compare-and-swap from "not set".
     In `refresh` the form is already set, and this step changes nothing.
  2. When the answer has no error, the form is the status form after step 1, and the answer
     has flags: the flags are stored and one `Event::MediaControl` is sent. In every other
     case nothing is stored and no event is sent.
  3. The kept id is cleared, only if it is still the id of this response (a
     compare-and-swap), so the id of a newer fetch of `refresh` stays.
  4. The response is given to the call that waits for it, if there is one (the connect). When
     no call waits (`refresh`), an answer without an error gets no `debug` line, and an error
     answer gets one `debug` line.
- At the connect step limit, or on an error answer, the connect call sets the legacy form with
  the same compare-and-swap from "not set", and then clears the kept id, also only if it is
  still its own id. Every clear of the kept id is such a compare-and-swap from the own id.
  This is a code rule: no test can force the race between a clear and a newer fetch. The unit
  test of `dispatch` checks only that the kept id is 0 after a match. The first side that
  sets the form decides, and the other side follows it: an answer that matches after the
  connect call set the legacy form stores no flags (step 2).
- An answer whose id is not kept any more takes the path of today for a response without a
  request: no effect, and one `debug` line or none (`client.rs:3379`).

Alternative: the connect call reads the answer after all start requests are done, as it does for
the other fetches (`client.rs:1345`). Rejected: a `MediaControlStatus` event between the answer
and that point would be ignored, and the older flags of the answer would then replace it.

Alternative: send `_mcc` first and the status form never. Rejected by the maintainer
(2026-12-24).

### D2. Commands use the form of the connection

- `media`, `volume` and `set_volume` of `companion::Client` send `MediaControlCommand` in the
  status form and `_mcc` in the legacy form. `AppleTv` calls them as today
  (`apple_tv.rs:1101`, `apple_tv.rs:1715`); the routing between MRP and Companion does not
  change (ADR 0020).
- `MediaControlCommand` has the key `MediaControlCommand` with the same numbers as `_mcc`,
  `MessageKeySkipSeconds` for `SkipBy` and `MessageKeyVolume` for `SetVolume`, both as 64-bit
  floats, as `_skpS` and `_vol` today (`message.rs:432`). `GetCaptionSettings` (12) is sent in
  the form of the connection and its answer is dropped, as today.
- The answer to `GetVolume` has `MessageKeyVolume`. `volume_response` reads `MessageKeyVolume`
  when the key is there, else `_vol`. It does not try `_vol` when `MessageKeyVolume` is there
  but is not a finite number. The error is `Error::InvalidField("_vol")` in every case, as
  today (`message.rs:450`, `client.rs:2534`), so no caller sees a new value. A device with
  tvOS 27.3 sends `MessageKeyVolume` as a 32-bit float (device, 2026-12-24). The OPACK reader
  gives both float sizes as one value (`crates/ratv-codec/src/opack.rs:700`), so the reader
  needs no extra case.
- **No fallback per command.** A `MediaControlCommand` that fails returns its error. It is not
  sent again as `_mcc`; the iPhone has no such fallback.
- **The volume commands stay.** The iPhone remote never sends 5 and 6. The maintainer decided
  that ratv keeps every message that only ratv sends.
- A caller that sends `MediaControl` with its own `request` call still sends `_mcc`
  (`client.rs:1720`). The type keeps its wire form.

Edge cases. Each follows what the call does today:

| Case | Result | As today in |
|------|--------|-------------|
| `SkipBy` not finite, `SetVolume` NaN | `Error::InvalidArgument`, nothing sent, in both forms. The check comes before the form is read | `client.rs:2507` |
| `SetVolume` out of range | limited to 0.0 to 1.0, -0.0 as 0.0, in both forms | `client.rs:2516` |
| Call after close | `Error::Closed`, nothing sent | `client.rs:2093` |
| Call on a handle without Companion | as today: MRP is used, or `Error::NotConnected` | `apple_tv.rs:757` |
| The device does not answer a command | `Error::NoAnswer` after `timeout`; it counts toward `max_silent_timeouts` | `client.rs:1758` |
| Outbox full | `Error::QueueFull`, nothing sent | `client.rs:865` |
| Two commands at the same time | each is its own request with its own answer | `client.rs:1740` |
| A command during the connect | not possible: the client is returned after the form is set | `client.rs:1368` |

### D3. Flags come from the form in use only

- `Event::MediaControl` is sent to `events()` for the form in use only, so a change gives one
  event. An event of the other form changes no flags, sends no `Event::MediaControl` and gets
  no `debug` line. `dispatch` checks the name of the event against the form before it parses
  the event.
- `Event::parse` of `ratv-companion` reads `MediaControlStatus` as `Event::MediaControl`, with
  flags 0 when `MediaControlFlags` is missing, as it does for `_iMC` without `_mcF`
  (`message.rs:1108`). The protocol crate does not choose between the forms; `ratv` does.
- An answer to `FetchMediaControlStatus` with flags, at connect and in `refresh`, is handled as
  a flags event: it sets the kept flags and sends one `Event::MediaControl`. The flags are not
  compared with the kept ones first. This is the rule of today for `_iMC`: each `_iMC` event
  gives one `Event::MediaControl`, also with the same flags (`client.rs:3353`).
- An answer without an error and without `MediaControlFlags` changes no flags and sends no
  event. This differs from an event without flags (flags 0), because an answer with another
  layout than the one seen on the device must not clear the flags.
- The flags value is read as today: an integer, cut to 32 bits (`message.rs:1109`).
- After a close, `media_controls` keeps its last value, as today.
- The `device-services` requirement "Media control flags" loses the sentence "The device usually
  sends the flags during connect." It is true only for the status form: the fetch answer
  brings them. In the legacy form they can come after `connect` returned (D1).

### D4. `refresh` asks in the form in use

- Legacy form: the `_iMC` registration, as today (`client.rs:2616`).
- Status form: `FetchMediaControlStatus`. `refresh` queues it and does not wait: the task reads
  the answer (D1) and sends the `Event::MediaControl`. So `refresh` gives one
  `Event::MediaControl` in both forms.
- The rest of `refresh` does not change: the now playing fetch, or the power state fetch, or no
  fetch, and `refresh_checks_connection` (`client.rs:2622`).

Edge cases:

| Case | Result | As today in |
|------|--------|-------------|
| The flags request cannot be queued (full outbox, closed) | `refresh` returns that error and sends no other fetch, in both forms | `client.rs:2621` |
| The device does not answer the flags fetch | nothing. No call waits, so there is no timeout and no silent timeout. The flags stay | new |
| The device answers the flags fetch with an error | one `debug` line. The flags and the form stay | new |
| The device answers the flags fetch after `refresh` returned | the task reads it: flags stored, one `Event::MediaControl`, no `debug` line | new |
| Two `refresh` calls at the same time, or a second one before the first answer | the kept id is replaced by the newer one. An answer to the older fetch is dropped as a response without a request | new |
| `refresh` after close | `Error::Closed` | `client.rs:2093` |
| The connection closes while a flags fetch waits | nothing to clean up: the kept id is one atomic value | new |

## Public API

`ratv`: no new item and no changed signature. Not breaking. Behavior changes: `connect` sends
one more request and, in the legacy form, one more event; `media`, `volume`, `set_volume` and
`refresh` send the status form on a device that answers the fetch.

`ratv-companion` (`ratv_companion::message`):

```rust
/// Asks for the media control flags (`FetchMediaControlStatus`, empty content).
pub struct FetchMediaControlStatus;                        // new

/// A media control command in the status form (`MediaControlCommand`).
pub struct MediaControlCommand(pub MediaControl);          // new

/// Reads `MediaControlFlags` from a `MediaControlStatus` event or from the answer to
/// `FetchMediaControlStatus`. `None` when the key is missing or is not a number.
pub fn media_control_status(msg: &Message<'_>) -> Option<MediaControlFlags>; // new
```

```rust
// Status form, built by hand with the protocol crate.
let mut out = Vec::new();
message::encode(&MediaControlCommand(MediaControl::SkipBy(10.0)), xid, &mut out);
// `out` holds the request `MediaControlCommand` with `MediaControlCommand` 7 and
// `MessageKeySkipSeconds` 10.0.
```

Without a new signature: `volume_response` reads `MessageKeyVolume`, else `_vol`; `Event::parse`
reads `MediaControlStatus` as `Event::MediaControl`. The second one is a behavior change for a
caller of `ratv-companion` that parses events itself: a device that sends both events gives two
values per change. `CHANGELOG.md` names it. `MediaControl` and `Interest` keep their form, for
the legacy form.

The new message types are not re-exported in `ratv::companion`. The list there has no request
struct such as `Interest` (`crates/ratv/src/companion/mod.rs:20`), and `ratv` needs no public
name for them. A caller that sends them with an own `request` call takes them from
`ratv_companion::message`. All values are typed (ADR 0040): the command is the existing enum,
and the flags are `MediaControlFlags`.

## Bounds

- Connect: one more start request, `FetchMediaControlStatus`, with the connect step limit. In
  the legacy form one more `_interest` event. The connect does not take longer than the
  connect step limit, as today.
- Close: in the legacy form one more `_interest` event than in the status form (at most 12
  close messages, 8 of them removals). It has the limits of the other removals of the close.
- The `FetchMediaControlStatus` whose answer the task reads: at most one kept transaction id
  per connection, in one atomic value. A fetch of `refresh` replaces the one that still waits.
  No timer and no queue entry is kept for it.
- The answer and the event are read from one received frame, which has the frame limit of
  today. The reader takes one integer and keeps 32 bits (ADR 0005).
- Commands: one request each, with the limit `timeout`, as today.

## Hot paths

- The read of an event (`dispatch`): the check of the form is one atomic load before the event
  is parsed. `dispatch_allocations` (`client.rs:3711`) stays and gets a `MediaControlStatus`
  event in the status form: it must allocate no more than the `_iMC` event of today (the OPACK
  message), and the stored flags must change to a value that differs from the one before
  (ADR 0037). It also gets an event of the form that is not in use: no more allocations, and
  the stored flags do not change.
- The read of a response (`dispatch`): one more atomic load for the compare with the kept id.
- A command: `MediaControlCommand` encodes into the outbox as `_mcc` does. No new allocation.

## Risks / Trade-offs

Failure Mode Analysis (the connection, parsers, the public API, hot paths):

- [The device does not answer `FetchMediaControlStatus` at all, so each connect waits for the
  connect step limit] → tvOS 27.3 answers the fetch within a few milliseconds, and it answers a
  request without a handler with an error at once (device, 2026-12-24). In the device
  check the connect took 39 to 104 ms (device, 2026-12-26). No older tvOS was at hand, so the
  risk stays for older versions.
- [A device answers `FetchMediaControlStatus` but ignores `MediaControlCommand`] → On tvOS 27.3
  the commands 1, 2 and 5 work (device, 2026-12-24). In the device check each command had its effect
  (device, 2026-12-26).
- [Both `_iMC` and `MediaControlStatus` arrive and a caller gets two events] → A device with
  tvOS 27.3 sends both for each change, `MediaControlStatus` just after `_iMC` (device,
  2026-12-24). Only the form in use is read, and no flags event is read before the form is set
  (D1, D3).
- [An event that comes right after the fetch answer is lost or is handled first] → The task
  reads the answer in the order of the received messages (D1); test in tasks.md 4.3.
- [The answer and the connect step limit come at the same time] → Both sides set the form with
  a compare-and-swap from "not set", and the flags of the answer are stored only when the
  status form was set (D1); tests in tasks.md 4.2 for an answer before and after the limit.
- [In the status form, with no `_iMC` registration, the device sends no `MediaControlStatus`
  event when the flags change] → The probe saw the event only next to `_iMC` on connections
  that registered `_iMC`. In the device check the event came with each change, without the `_iMC`
  registration (device, 2026-12-26).
- [A device that answers the fetch stops sending `_iMC`, and an older ratv release is used next
  to this one] → No effect on this change: each connection has its own registrations.
- [The legacy registration comes later than today, so the first flags come after `connect`
  returned and a caller reads `None`] → Accepted by the maintainer (D1). The registration is
  queued when the error answer arrives, not at the end of the connect. The rustdoc of `connect`
  and `media_controls` and `CHANGELOG.md` name it.
- [In the legacy form the device keeps a `MediaControlStatus` registration that is not used] →
  The device sends that event today without a registration (tvOS 27.2.1 and 27.3), and it is
  ignored.
- [`Event::parse` gives two values per change to a caller of `ratv-companion`] →
  `CHANGELOG.md` names the behavior change. `ratv` reads one form only.
- [A double goes over the wire with another size than the iPhone uses] → The size was not read.
  In the device check `SkipBy` moved the position by 10 seconds, and the device answered the
  volume that `SetVolume` set (device, 2026-12-26).
- [The fake device differs from a real device] → It answers the fetch and the commands in the
  forms of this file, and its error answer has the form that the fake device uses for a
  request without a handler. Tests, fake devices and fuzz targets meet the same rules as
  library code.

Trade-off: the source is a code read of one iOS version. A row marked `assumed` can be wrong.
The device check is the proof, and a part that fails is not shipped (ADR 0019).

## Migration Plan

Verification target: unit tests in `ratv-companion` and `ratv`; tests against the fake Companion
device in `crates/ratv/tests`; the fuzz target `companion`; the allocation test
`dispatch_allocations`; a test with a real Apple TV. Built with the feature sets of the project
context; the code needs `companion`, and the tests of the routing in
`crates/ratv/tests/both.rs` need `mrp` too.

Rollback: revert the commit. No stored data changes, and no caller of `ratv` changes code.

### Device check

The check is the last step before the commit (tasks.md phase 6). The maintainer is asked before
each run. A guided script sends each command itself and logs it with its time; the maintainer
watches the screen. No address, device name or other detail of the test setup goes into a
committed file. The build has `sensitive-logs` and logs at `trace`, so the message log shows
the content of the fetch answer.

On tvOS 27.3 or later:

1. Connect. Read from the log: the form (the status form is expected), the connect time, and
   that `media_controls` has the flags of the fetch answer when `connect` returns.
2. In a player app: each of the commands 1 to 4 and 7 to 11 with its effect on the screen;
   command 12 is answered. For a command without an effect, the script sends the same command
   as `_mcc` with an own `request` call in the same app and logs the result.
3. `volume` and `set_volume` on a setup where the device can change the volume.
4. Open a player, pause, go to the Home Screen, close the player: the flags follow, with one
   `Event::MediaControl` per change.
5. `refresh`: one `Event::MediaControl`.
6. Close and connect again; one command works.

On the oldest tvOS at hand: connect; the form (the legacy form is expected); the connect time;
one command of each kind (play, skip, volume) and the flags.

What follows from the result:

| Result | What is done |
|--------|--------------|
| The fetch is answered without an error, and every step works | Commit. Update the table of "The differences" with what the log showed |
| The fetch is not answered (silence) on a tested version | Stop: each connect to such a device would wait for the connect step limit. The change is not committed. Tell the maintainer; the choice is to keep the form of today for all devices and to name it as a kept difference |
| A command of step 2 has no effect or fails as `MediaControlCommand` and also as `_mcc` in the same app | An app limit, not a result for the form. Note it; try the command in another player app |
| `refresh` gives no `Event::MediaControl` in step 5 (no answer to the second fetch, or an answer without flags) | The status form is not shipped, as in the next row |
| The fetch is answered, but a command of step 2 works as `_mcc` and has no effect or fails as `MediaControlCommand`, or the flags do not follow in step 4 | The status form is not shipped (ADR 0019): the connect does not send the fetch and keeps the legacy form for all devices. The new message types and readers of `ratv-companion` stay only if the maintainer wants them. This file is updated, and the spec deltas are removed or reduced to what is shipped |
| Only `volume` or `set_volume` fails in the status form, and `_mcc` 5 and 6 work on the same connection | The two volume calls send `_mcc` in both forms (these messages are ratv's own; the iPhone sends neither). The `volume-and-outputs` delta is updated before the commit |
| `volume` or `set_volume` fails in the status form and `_mcc` 5 and 6 fail too, or the setup cannot change the volume | No result for the volume. The volume calls follow the form, and `crates/ratv/README.md` says that they were not tested in the status form |
| The fallback fails on the oldest tvOS at hand (a command or the flags do not work as before) | Not committed until fixed. The legacy form sends the messages of today, so a failure here is a bug of this change |
| The oldest tvOS at hand also answers the fetch without an error, or no older tvOS is at hand | No device ran the legacy form. It is covered by the tests against the fake device only, and the pull request says so |

The pull request names the Apple TV model and the tvOS version of each run.

## Open Questions

None. The device check answers what the code read left open; "Device check" says what follows
from each result.
