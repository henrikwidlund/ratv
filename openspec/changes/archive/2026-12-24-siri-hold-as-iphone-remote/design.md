# Design

## Context

Current State Analysis, measured against commit `32ba985`.

What ratv sends for a Siri hold over Companion:

- `Client::start_siri` (`crates/ratv/src/companion/siri.rs:75`) checks closed, Siri off and Siri
  active, sends `_siriStart` with `Client::request` and waits for the answer (`siri.rs:104`).
- `Siri::send_events` (`siri.rs:284`) sends `_siA` events of 5 packets with `Client::send_event`,
  no faster than real time.
- `Siri::finish` (`siri.rs:205`) sends the rest and then `_siriStop` with
  `Client::release_request` (`crates/ratv/src/companion/client.rs:624`). `Drop` (`siri.rs:363`)
  queues `_siriStop` with `queue_event(.., true)`.
- No `_hidC` message is sent. `HidCommand::Siri` (`crates/ratv-companion/src/message.rs:271`) is
  used only for key calls.
- `SiriStart` and `SiriStop` (`message.rs:799`, `message.rs:824`) write `_vtDurMs` 0 and
  `_vtTwoShotSec` 0 as integers (`message.rs:846`). With `ptt_flags` they add `_isVT` 0 and
  `_pttEligible` 1 as integers to the message header (`message.rs:857`).
- `SiriAudio` (`message.rs:869`) writes the level as the 64-bit float 1.0 (`message.rs:888`).
  `Encoder::float` (`crates/ratv-codec/src/opack.rs:361`) writes only 64-bit floats; the decoder
  reads both sizes (`opack.rs:690`).
- `ButtonState` (`message.rs:286`) has `Down` 1 and `Up` 2. `Hid` (`message.rs:295`) writes
  `_hBtS` and `_hidC`. `Client::button_down` (`client.rs:923`) returns a `ButtonHold`, whose
  `release` and `Drop` (`client.rs:1456`, `client.rs:1474`) follow ADR 0033.
- The connect reads the Siri setting from `_siriInfo` of the system information
  (`client.rs:539`) and later from the `SiriStatus` event (`client.rs:1701`). It sends
  `FetchAttentionState`, `FetchSupportedActions` and `FetchNowPlaying` (`client.rs:526`), each
  with its own time limit inside one `tokio::join!` (`client.rs:504`), and logs an error of an
  optional request (`client.rs:552`).
- `Client::last_power_state` (`client.rs:1147`) gives the last attention state; code 1 is
  `AttentionState::Asleep` (`message.rs:571`).
- The task answers `_siriEndpoint` with an empty response and counts it (`client.rs:1736`). A new
  count after the first audio sets `Siri::ended` (`siri.rs:254`): later audio is dropped, and no
  `_siriStop` is sent.
- `AppleTv::start_siri` (`crates/ratv/src/apple_tv.rs:1602`) uses Companion first. `ratv::Siri`
  (`crates/ratv/src/siri.rs:17`) has `send`, `push_pcm`, `ended` and `finish`.
- The fake Companion device logs each `_hidC` as (command, state)
  (`crates/ratv/tests/support/companion_device.rs:821`) and the Siri messages
  (`companion_device.rs:632`).

What the iPhone remote sends, from a code read of iOS 27.3.1 (iPhone17,3, build 24C101). Places:
`TVRUISiriManager`, `-[TVRUIRemoteViewController generatedButtonEvent:]`,
`-[TVRCRPCompanionLinkClientWrapper sendButtonEvent:]` and `_handleSideEffectsForEvent:`,
`-[TVRCHIDSession _stateForButtonEvent:]`, `RPSiriSession`,
`-[RPConnectionCore sendEncryptedRequestID:request:xpcID:options:responseHandler:]`.

| # | iPhone | ratv at `32ba985` | This change |
|---|--------|-------------------|-------------|
| 1 | Side button down: `_hidC` 10 with `_hBtS` 0 | not sent | sent (D1) |
| 2 | Long press: `_hidC` 10 with `_hBtS` 1; `_siriStart` when that request is answered | only `_siriStart` | sent (D1) |
| 3 | Release: `_hidC` 10 with `_hBtS` 2 first, then `_siriStop` | only `_siriStop` | sent (D2) |
| 4 | Recording starts before `_siriStart` is sent; audio does not wait for the answer | waits for the answer | no wait (D3) |
| 5 | `_vtDurMs`, `_vtTwoShotSec` as 64-bit floats | integers | floats (D4) |
| 6 | `_pttEligible`, `_isVT` only when true, as boolean; both false on iOS | `ptt_flags` sends integers | Apple form (D4) |
| 7 | `_siA` level from the microphone meter, 10^(dB/20), as 32-bit float | 1.0 as 64-bit float | D5 |
| 8 | `_siA`: Opus, 16 kHz, mono, 320 frames per packet, 5 packets per event (buffer 0.1 s) | the same | no change |
| 9 | No `_siriEndpoint` handler on iOS | answers, stops the audio | error answer, audio goes on (D9) |
| 10 | Recording limit timer of 60 s; on iOS it only logs | no limit | no change |
| 11 | Sends `FetchSiriStatus` | reads `_siriInfo` and `SiriStatus` | sent at connect (D8) |
| 12 | No `_siriStart` when the attention state is 1; the key messages are still sent | no check | D6 |
| 13 | Menu and Back end the Siri session before their key is sent | no rule | D7 |
| 14 | Siri messages have no other header fields on iOS | the same | no change |

Not read in the iOS code: the hop between processes from the remote UI to the code that sends
`_hidC` (a filter there is possible), the header fields of the `_hidC` request, where
`FetchSiriStatus` is sent from, and the form of its answer. The meaning of attention state 1 as
"asleep" comes from the Companion codes that ratv already uses.

From the tvOS 27.3.1 code (rapportd, code read): `_hBtS` 0 is injected as key down and then key
up. In the device test (see "Device test" under Migration Plan), the click alone showed nothing
on the screen.

## Goals / Non-Goals

**Goals:**
- A Companion Siri hold sends the messages of the table, in that order and with those types.
- ADR 0033 holds for the Siri key on every exit path.
- The hot path (`send` between events) allocates nothing.

**Non-Goals:**
- MRP Siri. The iPhone does not use MRP for Siri; `mrp::Siri` does not change.
- A fix for the Siri AI report. The user reported on 2026-12-24 that the side button of the iPhone
  remote also opens Siri in a text field when Siri AI is on, so the iPhone messages do not dictate
  there either.
- The push-to-talk session of tvOS (`_siriStartWhileRecording`, the sender ID option): off on iOS.
- A recording limit: the limit timer of the iPhone sends nothing on iOS.

## Decisions

### D1. The start sends the Siri key first

`start_siri` runs its checks (closed, Siri off, Siri active; they send nothing) and makes the
`Siri` value right after them, as today (`siri.rs:88`), so its `Drop` frees the active flag on
every exit path. Then a new private call of `Client` presses the Siri key and returns the
`ButtonHold` (its fields are private to `client.rs`):

1. It queues `HidClick { command: Siri }` (`_hBtS` 0) and `Hid { Siri, Down }` as two requests
   with no await between them, both or neither, as `queue_events` does (`client.rs:742`). It
   makes the `ButtonHold` armed right after that, before the first wait, so a dropped future
   queues the release, as in `button_down` (`client.rs:923`).
2. It waits for the answer to the click, then for the answer to the press. Both waits share one
   deadline: `ClientOptions::timeout` from the time the two requests were queued.
3. When a wait fails, a request that is still in the outbox is removed. The `ButtonHold` is
   disarmed only when the press was removed, so it was not sent. A wait that ends with
   `Error::NoAnswer` counts as a silent timeout, as in `send_request`; the two requests count
   once.

Then `start_siri` sends `_siriStart`.

- An error of the click or of the press fails `start_siri`, and no `_siriStart` is sent. The
  click needs no release: the device makes key down and key up from it.
- When the two requests cannot be queued (`QueueFull`, `Closed`), nothing is sent. When the
  device does not read, the click reaches its time limit first, both requests are removed, and
  `start_siri` fails with `Error::SendTimeout`; nothing is sent later. When the press was not
  sent (`Error::is_not_sent`), no release is sent. In every other case, also when only the click
  fails, the key release is queued.
- `HidClick` is a new message type in `ratv-companion`. A new `ButtonState` variant would break
  callers that match on the enum.

Alternative: send only `_hBtS` 1 and 2, as the on-screen Siri button of Apple does. Rejected by
the maintainer (2026-12-24): the side button is the common path of the iPhone.

### D2. The release is the key up, then `_siriStop`

`finish`: the rest of the audio, then `ButtonHold::release` (waits for the answer), then
`_siriStop` with `release_request` (waits for the answer), as the iPhone sends `_siriStop` when
the key request is answered. Both skip the outbox size limit.

- When the key release fails, `_siriStop` is still sent with `release_request`.
- `Error::SendTimeout` of a release message: the message was removed from the outbox, so `Drop`
  queues it again without a time limit. `ButtonHold` does this for the key (`client.rs:1465`);
  `Siri` keeps doing it for `_siriStop` (`siri.rs:233`) with a field of its own, "queue the stop
  again", which `Drop` reads without the swap of D7. The key up is queued again when
  `ButtonHold::release` returns, so it is still before `_siriStop` in the outbox.
- `Drop` queues the key up first and then `_siriStop`. `Siri::drop` drops the `ButtonHold` itself
  first, which queues the key up, and then queues `_siriStop`, because the fields of a value are
  dropped after the body of `drop`.
- After a Menu key ended the session (D7): the key up is still sent, no `_siriStop`. An
  `Error::Closed` of that key up is not returned by `finish`. An endpoint does not end the
  session (D9): after it, the release is the key up and then `_siriStop`.
- `finish` checks the start answer first (D3). With a start error it does not send the rest of
  the audio.
- The result of `finish`, first match: (1) an error of the encoder or of an audio send: `finish`
  returns at once and `Drop` releases, as today (`siri.rs:214`, `siri.rs:217`); (2) the first
  error of a release message, except `Error::Closed` of the key up after the session ended;
  (3) the start error (D3); (4) `Ok` when a Menu key ended the session, also when `finish` sees
  it only at the swap of D7 (it got 0 and did not send `_siriStop`); (5) `Error::SiriNoAudio`
  when no audio was sent; (6) `Ok`.
- Which side sends `_siriStop` is decided by one flag, see D7.

### D3. The start does not wait for the answer

`start_siri` queues `_siriStart` and returns. `Siri` keeps the pending answer.

- `Client` gets a private call that queues a request and returns a pending value: the receiver
  of the answer, the deadline (`ClientOptions::timeout` from the queue time), the outbox entry,
  and the two counters that `send_request` reads before it queues (`client.rs:647`,
  `client.rs:648`). A second private call checks the pending value without a wait and does what
  `send_request` does after its wait (`client.rs:650`):
  1. An answer has come: `Ok`, or the error of the device.
  2. The connection closed: the entry is removed from the outbox; `Error::Closed` when it was
     still there, else `Error::Disconnected`. After the session ended, this is not a start
     error.
  3. The deadline passed: the entry is removed from the outbox; `Error::SendTimeout` when it was
     still there, else `Error::NoAnswer` and the silent timeout count (`client.rs:696`), once.
  The steps are tried in this order. An answer that came after the deadline but before the
  check counts as an answer. So the rules for a device that stopped answering stay the same
  (`max_silent_timeouts`).
- `send` checks in this order: packet size, ended, closed connection (`Error::Closed`), then the
  pending answer. `push_pcm` has no size check; the rest is the same. `finish` checks the pending
  answer before the release and once more after the release messages were answered, so an error
  answer that came while it waited is not lost. `finish` does not wait for an answer that has not
  come. It also checks between the key up and `_siriStop`: a key up that got `Error::SendTimeout`
  ends after the deadline of the start, so a start that was not sent is seen there and no
  `_siriStop` is queued. A start that was not sent also clears "queue the stop again" (D2).
- An error from the check is stored as the start error. `ratv::Error` is not `Clone`, so a private
  function makes a copy for each call, for the variants that a start can give: the device error (its
  inner value is `Clone`), `NoAnswer`, `SendTimeout`, `Closed` and `Disconnected`, as
  `connect_error` does (`client.rs:572`). After a start error, `send` and `push_pcm` fail with it
  and drop the audio they got. `finish` releases: the key up, and `_siriStop` unless the start was
  not sent (`Error::is_not_sent`), and then returns as D2 says.
- When `_siriStart` cannot be queued (`QueueFull`, `Closed`), `start_siri` fails, and the key
  release is queued.
- When the `Siri` is dropped, the pending value is dropped with it; a late answer is then ignored
  by the task, as for a request whose future was dropped.
- A start error after `start_siri` returned is a behavior change for callers. The rustdoc of
  `start_siri`, `send` and `finish` says it, and `CHANGELOG.md` names it.

Alternative: keep the wait. On the wire it differs only when the device answers later than the
first audio event. Rejected by the maintainer (2026-12-24).

### D4. Number types and the push-to-talk field

- `siri_content` writes `_vtDurMs` and `_vtTwoShotSec` with `Encoder::float(0.0)`.
- With `ptt_flags`, the header gets one field: `_pttEligible` as `Encoder::bool(true)`. No
  `_isVT`. The field stays off by default (maintainer, 2026-12-24). The iPhone never sends it;
  tvOS as a sender would, in this form.

### D5. The level of an audio event

- `Encoder::float32` is new in `ratv-codec` (tag `0x35`, 4 bytes). It adds its value to the
  reference table, as `float` does (`opack.rs:366`), because the decoder counts it there.
  `SiriAudio` gets a public field `gain: f32` and writes it with `float32`. This breaks code that
  builds `SiriAudio` by hand in `ratv-companion`; the type is a low-level message and has no
  `non_exhaustive`. See "Public API".
- `Siri` keeps `levels: Vec<u64>` next to `sizes`: always one entry per kept packet, pushed in
  the same place as the size and drained with it. So the two never differ in length, also when
  a caller mixes `send` and `push_pcm` or the encoder fails.
- `push_pcm`: `Siri` measures the PCM itself, without a change to `ratv_mrp::VoiceEncoder`. It
  keeps the sum of squares and the sample count of the frame that is not full yet. The entry of
  a packet is the sum of squares of its 320 samples as `u64`, which is exact. `finish` closes
  the last frame with the sum of the samples it has, so the silence counts as zeros. When the
  encoder fails, it drops its part frame, and `Siri` clears the sum and the count too. The level
  of an event is `sqrt(sum / (packets * 320)) / 32768`, computed once per event in `f64` and
  limited to 1.0.
- `send`: the entry of a packet is `u64::MAX`, which means "use the gain". An event with such an
  entry gets the gain that is set when the event is sent.
- `set_gain(f32)`: stores the value, limited to 0.0..=1.0. NaN is stored as 1.0. 1.0 is also
  sent when no gain was set. No error type: a level outside the range has one clear meaning.
- No allocation on the hot path: `levels` grows like `sizes`. The allocation test of the handle
  send must still pass.

Alternative for `send`: decode each Opus packet to measure it. Rejected (maintainer,
2026-12-24): CPU and allocations on the hot path.

### D6. No Siri session while the device is asleep

After the three checks, when `last_power_state()` is `AttentionState::Asleep`: send the click,
the press and the release (waiting for each answer, release with `ButtonHold::release`), send no
`_siriStart`, and fail with the new `Error::SiriAsleep`. An error of a key message is returned
instead. `Unknown`, `Screensaver`, `Awake` and `Idle` start Siri.

`Error::SiriAsleep`: `is_not_sent` false (the key was sent), `is_transient` false (the caller
must wake the device first). `AppleTv::start_siri` returns it and does not try MRP, as for
`SiriDisabled`.

Alternative: send nothing. Rejected by the maintainer (2026-12-24): the iPhone sends the key.

### D7. A Menu key ends the Siri session

The iPhone ends its Siri session when Menu or Back is pressed. ratv has one command for both:
`HidCommand::Menu`.

- The shared state of the client gets one atomic value "stop owed": 0 (no), 1 (yes) or 2 (yes,
  with `ptt_flags`). `start_siri` sets it right after `_siriStart` was queued. When a `Siri` is
  dropped, the value is 0 again. It also gets a counter `siri_stops`, which a `Siri` reads to see
  a Menu key that ended its session.
- Only the side that takes the value with one atomic swap to 0, and gets 1 or 2, sends
  `_siriStop`. `Siri` takes it in `finish` and in `Drop`, right before it would send `_siriStop`.
  It also takes it, and sends nothing, when it sees that the start was not sent. So `_siriStop`
  is sent at most once for a session, also when Menu and `finish` run in two tasks.
- `Client::button` (`client.rs:891`), which every key press of the client uses (`press`, `hold`,
  `button_down`, `double_tap`, and the key calls of `AppleTv` that use Companion), takes the value
  when the command is `Menu` and the state is `ButtonState::Down`. A Menu key up does nothing: the
  iPhone session is gone after the key down, and it is not known what the iPhone does for a Menu
  that was down before the hold. When the value was 1 or 2, it adds one to `siri_stops` and queues
  `_siriStop` with `queue_event(.., true)` before the key message.
- `Siri` reads `siri_stops` in `ended` (`siri.rs:254`) and in `check_ended` (`siri.rs:260`). A
  new value sets `ended`, also before the first audio. It is the only cause of `ended` (D9). Then
  the rules of an ended session apply: later audio is dropped with `Ok`, the release sends only
  the key up, `finish` returns `Ok`.
- Only keys of the same Companion client count. A Menu over MRP does not end a Companion Siri.
- `Siri` sees a start that was not sent only in its next call. A Menu key down before that call
  still sends `_siriStop`. This is accepted: the device gets one `_siriStop` for a session that
  it never saw.
- `AppleTv::play_pause` can press Menu to leave the screensaver
  (`crates/ratv/src/apple_tv.rs:1153`). That press ends a Siri session too.

### D8. The connect sends `FetchSiriStatus`

A new message `FetchSiriStatus` (request, empty content) joins the `tokio::join!` of the connect
as its last request, after `FetchNowPlaying` (`client.rs:530`) and so after `TVRCSessionStart`. It
has its own time limit like the other optional requests.

- A new public reader in `ratv-companion`, `message::siri_status_enabled`, reads the answer with
  the private reader of `_siriInfo` (`message::siri_info_enabled`, `message.rs:601`): first from
  the content as a whole, then from a `_siriInfo` field of it. The `companion` fuzz target calls
  it.
- The connect combines both answers: the value of the fetch when it can be read, else the value
  of the system information. It stores the result once, with the `compare_exchange` that is
  there today (`client.rs:547`), so a `SiriStatus` event that came first stays.
- An error, no answer or an answer that cannot be read changes nothing. A failed request is
  logged at `debug` with the other optional requests (`client.rs:552`), without content.
  It does not fail the connect and does not count as a silent timeout. When the device does not
  answer, the connect takes the full time limit of a start request, as for the other optional
  requests.

The form of the answer is not known from the code read. The device test (tasks.md) reads it
from the message log that exists, in a build with `sensitive-logs` at `trace`. When the device
shows another form, the reader and this file are updated in the same pull request. Result of
the device test: the answer has `deviceCapabilitiesV2` directly in its content, the first form
that the reader tries.

### D9. `_siriEndpoint` gets the answer of a missing handler

The Apple TV sends the request `_siriEndpoint` when it stops listening. The iPhone remote has no
handler for it (row 9). The maintainer decided on 2026-12-24 to do what the iPhone does, in all
three parts:

1. The answer. ratv answers with the error that Rapport gives for a request without a handler:
   a response with the `_x` of the request, `_rT` 0, `_ec` 58822 (-6714 as an unsigned 16-bit
   value), `_ed` "RPErrorDomain", an empty `_c`, and no `_em`. `SiriEndpointReply` keeps its name
   and gets these three header fields. It has no `_i`: `message::encode` writes `_i` for
   requests and events only, because the responses of the device have none (maintainer,
   2026-12-24). It still skips the outbox size limit.
2. The audio goes on. An endpoint does not end the session in the library. `Siri::ended` is true
   only after a Menu key (D7). Audio given after an endpoint is sent as before it. The counter
   `siri_endpoints` and the `endpoints` field of `Siri` are removed.
3. `_siriStop` is always sent. `finish` and the drop send the key up and then `_siriStop` also
   after an endpoint. The two cases without `_siriStop` stay: the start was not sent, or a Menu
   key sent it.

`Event::SiriEndpoint` still goes to the receivers of `Client::events`, so a caller can see that
the device stopped listening.

Evidence for the form of the answer: an Apple TV 4K (AppleTV18,1, tvOS 27.3, build 24K312)
gave this answer to a request with an unknown name on 2026-12-24. The answer of the device had
no `_i`. Assumed: the iPhone gives the same form, because it uses the same framework. Not read:
the iOS code that writes these fields, and whether the iPhone registers interest for
`_siriEndpoint`. ratv keeps its registration.

Alternatives, not chosen by the maintainer (2026-12-24):

- Keep the empty answer and the end of the session. It differs from the iPhone in all three
  parts.
- Only the error answer. The audio would still stop and `_siriStop` would not be sent.
- The error answer and `_siriStop`, with the audio still stopped. The iPhone sends audio until
  the release.

## Public API

```rust
// ratv::companion
impl Siri {
    /// Sets the level of the audio events sent after this call, for packets
    /// of `send`. 0.0 to 1.0; other values are limited, NaN counts as 1.0.
    pub fn set_gain(&mut self, gain: f32);
}

// ratv
impl Siri {
    /// As `companion::Siri::set_gain`. Does nothing over MRP.
    pub fn set_gain(&mut self, gain: f32);
}

pub enum Error {
    // ...
    /// Siri was not started because the device is asleep.
    SiriAsleep,
}

// ratv_companion::message
pub struct HidClick { pub command: HidCommand }   // `_hidC` with `_hBtS` 0
pub struct FetchSiriStatus;                        // request, empty content
pub fn siri_status_enabled(msg: &Message<'_>) -> Option<bool>; // reads its answer
pub struct SiriAudio<'a> { pub data: &'a [u8], pub sizes: &'a [u16], pub gain: f32 }

// ratv_codec::opack
impl Encoder<'_> {
    pub fn float32(&mut self, v: f32) -> &mut Self;
}
```

```rust
let mut siri = tv.start_siri().await?; // key down, `_siriStart` queued
siri.set_gain(0.3);                    // only for Opus packets from `send`
siri.send(&packet).await?;             // a start error shows here
siri.finish().await?;                  // key up, `_siriStop`
```

Behavior changes without a new signature: `companion::Siri::ended` and `ratv::Siri::ended` are
true only after a Menu key ended the session, not after an endpoint. `SiriEndpointReply` of
`ratv-companion` encodes the error answer of D9, and `message::encode` writes no `_i` for a
response.

**BREAKING** for `ratv-companion`: `SiriAudio` gets a new public field, so code that builds it
must set `gain`. `ratv` does not re-export `SiriAudio`. Not breaking for `ratv`: `ratv::Error` is
`non_exhaustive` (`crates/ratv/src/error.rs:68`).

## Bounds

- `levels` has one `u64` per kept packet, the same count as `sizes`.
- The pending `_siriStart` answer: one receiver, time limit `ClientOptions::timeout`. When it
  passes, the start error is `Error::NoAnswer("_siriStart")`, or `Error::SendTimeout` when the
  message was still in the outbox.
- `finish` waits at most for the pacing of the kept audio plus two times
  `ClientOptions::timeout`: one for the key up and one for `_siriStop`.
- `start_siri` waits for the answers to the click and the press, together at most
  `ClientOptions::timeout`; on the asleep path also for the key up, so at most two times that.
- A Siri hold adds 3 `_hidC` requests. The release messages skip the outbox size limit, as
  before (ADR 0033, item 3).
- `FetchSiriStatus`: one request per connect, with the time limit of a start request.

## Risks / Trade-offs

Failure Mode Analysis (Siri audio streaming, the connection, the public API, hot path):

- [The `_hBtS` 0 click does something on the screen, for example with Siri AI] → Device test on
  tvOS 27.3 before the merge; a pre-release of the driver for the reporting user. If it fails,
  the click is removed and this file is updated (ADR 0019).
- [The process hop that was not read drops the button event that becomes the `_hBtS` 0 click, so the
  iPhone does not send it] → The same device test; the click is the only part that depends on it.
- [The key up before `_siriStop` makes tvOS stop Siri early, and the answer is lost] → Device
  test with a real question, with `send` and with `push_pcm`.
- [A start error comes after `start_siri` returned, and a caller that only checks `start_siri`
  misses it] → `send` and `finish` return it; rustdoc and `CHANGELOG.md` say it.
- [The key stays down after a failed start, a dropped future or a closed connection] →
  `ButtonHold` owns the key from the press on; tests for each exit path in tasks.md.
- [`_siriStop` is sent twice: by Menu and by `finish` in two tasks] → one atomic value; only the
  side that swaps it to 0 sends `_siriStop` (D7). Test in tasks.md.
- [The Menu key does not fit in the outbox after `_siriStop` was queued] → The session is ended
  and no Menu is sent; the caller gets `Error::QueueFull` and `Siri::ended` is true.
- [`levels` and `sizes` differ in length and a slice panics] → One entry per kept packet, pushed
  and drained together (D5); unit test that mixes `send` and `push_pcm`.
- [`FetchSiriStatus` has no answer on some tvOS version] → It does not fail the connect. The
  connect then takes the full time limit of a start request, as for the other optional
  requests. Test with a fake device that does not answer.
- [The answer of `FetchSiriStatus` has account data] → No new log line for it. The message log
  that exists shows content only with `sensitive-logs` (ADR 0036).
- [`_siriStart` is removed from the outbox at its time limit, but audio events queued behind it
  and the key up are still sent when the device reads again] → Accepted: the device was not
  reading for a full timeout. No `_siriStop` is sent for a start that was not sent.
- [Right after a wake, the last attention state is still asleep, and `start_siri` fails with
  `Error::SiriAsleep`] → The rustdoc says to wait for the awake state after a wake.
- [A Menu key down ends a Siri session that the caller did not mean to end, for example from
  `play_pause` on the screensaver] → It is what the iPhone does for Menu; the rustdoc names it.
- [The level math costs time in `push_pcm`] → One pass over the samples, no allocation; the
  allocation tests stay.
- [Attention state 1 is not "asleep" in the iPhone code] → The wire code is the same value that
  ratv maps to `Asleep`; the device test checks a Siri hold on a sleeping device.
- [A device that is asleep wakes from the Siri key] → It does not: in the device test it stayed
  asleep, and `start_siri` failed with `Error::SiriAsleep`.
- [On tvOS 27.2.1, the dimmed Siri layer stayed on the screen when Siri was held past the end of
  listening, also with Apple's Siri Remote. With D9 a caller that keeps sending after the
  endpoint holds Siri longer] → The device test of D9 checked a hold that went on 5.6 s after
  the endpoint on tvOS 27.3: no dimmed layer stayed. The rustdoc of `finish` keeps the advice to
  release before the device stops listening, and names `Event::SiriEndpoint`.
- [The error answer to `_siriEndpoint` makes tvOS log an error or act in another way than for the
  empty answer] → It is what the iPhone remote gives. The same device test checks that Siri
  still answers.

## Migration Plan

Verification target: unit tests in `ratv-codec`, `ratv-companion` and `ratv`; tests against the
fake Companion device in `crates/ratv/tests`; the allocation tests of the Siri send; a test with
a real Apple TV (tvOS 27.3). Built with the feature sets of the project context; the Siri code
needs `companion`, `push_pcm` needs `opus`. Fuzz: no parser of device data changes, but the new
public reader `siri_status_enabled` is called from the `companion` fuzz target.

Rollback: revert the commit. No stored data changes.

### Device test

Run on 2026-12-24 with an Apple TV 4K (AppleTV18,1), tvOS 27.3 (build 24K312), Siri AI off,
before D9 was built:

- The `_hBtS` 0 click alone showed nothing on the screen.
- A hold on the Home Screen with a spoken question got an answer, with `send` and with
  `push_pcm`. The answer card stayed on the screen, as it does with Apple's Siri Remote.
- With a text field in focus, the hold dictated into the field.
- With `ptt_flags` on, Siri opened but gave no answer. The maintainer kept the option on
  2026-12-24: it is off by default, it was not tested on a device with Siri AI, and its rustdoc
  names this result.
- Menu while held closed Siri, and `finish` returned `Ok`.
- With the device asleep, `start_siri` failed with `Error::SiriAsleep`, and the device stayed
  asleep.
- The `FetchSiriStatus` answer has `deviceCapabilitiesV2` directly in its content, so
  `siri_status_enabled` fits (D8).
- In the holds on the Home Screen without `ptt_flags`, the device sent `_siriEndpoint` within
  about 10 ms after `_siriStop`, and with a text field in focus about 20 ms after it. So the
  endpoint came after the release in these runs.

Run of D9 on the same day and device (tasks.md 5.9):

- A hold on the Home Screen with `push_pcm` got an answer. The device sent `_siriEndpoint` about
  7 ms after `_siriStop`, got the error answer, and still answered the question.
- A hold with the question and then 6 s of silence: the device sent `_siriEndpoint` 2.7 s after
  the start, during the audio. The library sent audio for 5.6 s more, then the key up and
  `_siriStop`; all were answered without an error. Siri answered the question. The answer card
  closed with Menu, the screen was not dimmed after it, and the remote could move on the Home
  Screen.
- With a text field in focus, the hold dictated into the field. The device sent `_siriEndpoint`
  about 10 ms after the answer to `_siriStop`.

Not tested: Siri AI on.

## Open Questions

None.
