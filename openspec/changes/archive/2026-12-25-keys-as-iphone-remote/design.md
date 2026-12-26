# Design

## Context

See proposal.md for the reason. This file compares the key calls of ratv with the iPhone remote
and says how each difference is removed.

### Sources and evidence

The iPhone side comes from a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteUI,
TVRemoteCore, Rapport). The device side comes from a code read of tvOS 27.3.1 (AppleTV18,1,
build 24K330: rapportd). No capture of an iPhone exists. A probe on a real Apple TV with tvOS
27.3 on 2026-12-24 sent the codes 15 to 19 as raw `_hidC` down and up, and one `_hidC` with
`_hBtS` 0. A second probe on the same day held code 19 for 2 s and pressed it while the device
slept. Their results are in the rows marked `device (tvOS 27.3, 2026-12-24)`.

Each row of the tables below has an evidence level:

- `code`: read in the iOS code or the tvOS code.
- `device`: seen in a test with a real Apple TV.

Two facts hold for all rows:

- Release iOS sends keys as `_hidC` only while the feature flag `TVRemoteCore/InputEvents` is
  off. The flag is not in the feature flag file of iOS 27.3.1, so it is assumed to be off. With
  the flag on, the iPhone would use other names (`HIDCommand`, `HIDButtonState`). ratv keeps
  `_hidC`.
- A `_hidC` message is a request with the two integer keys `_hBtS` and `_hidC`. ratv sends the
  same (`crates/ratv-companion/src/message.rs:349`).

### Current State Analysis

Measured against commit `3be1bcb`. Short names: `message.rs` is
`crates/ratv-companion/src/message.rs`, `client.rs` is `crates/ratv/src/companion/client.rs`,
`apple_tv.rs` is `crates/ratv/src/apple_tv.rs`, `mrp.rs` is `crates/ratv/src/mrp.rs`, `hid.rs`
is `crates/ratv-mrp/src/hid.rs`, `companion_device.rs` is
`crates/ratv/tests/support/companion_device.rs`, `companion.rs` is
`crates/ratv/tests/companion.rs`.

Counts today: `HidCommand` has 19 codes (`message.rs:308`). `Key` has 20 keys
(`apple_tv.rs:173`): 13 map to both protocols, 6 only to Companion and 1 only to MRP
(`apple_tv.rs:200`, `apple_tv.rs:225`). The MRP `Button` has 18 buttons, one of them `Mute`
(`hid.rs:27`); no `Key` maps to it. A Companion `press` sends 2 requests, one after the answer
to the other (`client.rs:1350`). `HidClick` has 1 user, the Siri key (`client.rs:1163`).

#### Key codes 15 to 19

| # | iPhone | ratv at `3be1bcb` | Evidence | This change |
|---|--------|-------------------|----------|-------------|
| 1 | `_hidC` 15 is PageUp, 16 PageDown, 17 Guide, 18 Mute, 19 Power. The name table of tvOS has the same order. tvOS maps 15 to the keyboard Page Up key, 16 to Page Down, 18 to Mute and 19 to Power | 15 `ChannelIncrement`, 16 `ChannelDecrement`, 17 `Guide`, 18 `PageUp`, 19 `PageDown` (`message.rs:323`); `Key::PageUp` sends 18 and `Key::PageDown` sends 19 (`apple_tv.rs:215`) | code | Apple's meaning (D1) |
| 2 | No channel codes exist. The channel buttons and the page buttons both send 15 and 16 | `Key::ChannelUp` and `ChannelDown` send 15 and 16 (`apple_tv.rs:218`). On the test device, 15 and 16 showed nothing while a video played | code, device (tvOS 27.3, 2026-12-24) | channel names removed (D1) |
| 3 | Mute button: `_hidC` 18, down and up. Shown only while the media control flags have the volume bit | no Mute key; `set_muted` is MRP only (`apple_tv.rs:1691`). `Key::PageUp` sends code 18. The living `keys-and-touch` spec says that it did nothing on the test device; on the test device with tvOS 27.3, code 18 muted the content | code, device (tvOS 27.3, 2026-12-24) | `Key::Mute` (D1, D2) |
| 4 | Power button: `_hidC` 19, down and up. In the set of supported buttons only for some devices. Wake (13) and Sleep (12) are always in the set | no Power key; `turn_on` and `turn_off` send 13 and 12 (`client.rs:1785`, `client.rs:1799`). `Key::PageDown` sends code 19. On the test device, code 19 down and up opened Control Center, and the device did not go to sleep. Code 19 held for 2 s put the device to sleep 0.8 s after the down event, before the up event (`TVSystemStatus` Asleep). A press of code 19 while asleep woke the device; the power state that ratv reports still said Asleep 5 s later (no `TVSystemStatus` event came) | code, device (tvOS 27.3, 2026-12-24) | `Key::Power` (D1); `control_center` presses it (D3); `turn_on` and `turn_off` stay |
| 5 | Control Center: Home (`_hidC` 7) down, 2.0 s, Home up | `control_center` presses `Key::PageDown`, which is code 19 (`apple_tv.rs:886`). On the test device, code 19 opened Control Center | code, device (tvOS 27.3, 2026-12-24) | code 19 stays, a named difference (D3) |

#### Key timing

| # | iPhone | ratv at `3be1bcb` | Evidence | This change |
|---|--------|-------------------|----------|-------------|
| 6 | A tap of an arrow, of the touch area or of a volume key makes key down and key up in one call, with no delay. The up request does not wait for the answer to the down request | `press` waits for the answer to the down request, then sends the up request (`client.rs:1350`) | code | no wait (D4) |
| 7 | "Tapped" events are one `_hidC` message with `_hBtS` 0. The iPhone makes them for Mute, Home, the left arrow and PlayPause in its player command handler. tvOS makes key down and then key up at once from state 0 | `HidClick` exists (`message.rs:367`) and is used only for the Siri key (`client.rs:1163`). On the test device, one `_hidC` with `_hBtS` 0 of the left arrow moved the focus one step | code, device (tvOS 27.3, 2026-12-24) | `click` (D5) |
| 8 | A button of the panel that is held sends down at finger down and up at finger up, with no repeat messages | `hold` (`client.rs:1423`) and `button_down` (`client.rs:1365`) have the same form | code | no change |

tvOS delays a Select up that comes 20 ms or less after its down by 20 ms (code read of
rapportd). So a press with no wait is safe for Select.

#### The fake devices

The fake Companion device logs each key event as (code, state) (`companion_device.rs:37`) and
answers it, except code 11 (`companion_device.rs:1447`). It can hold or refuse only the Menu
key (`companion_device.rs:106`, `companion_device.rs:116`) and the Siri key. The tests can stop
the writes of the client after a number of writes (`Gate::writes_left`, `companion.rs:398`).
The fake MRP device logs each button event (`crates/ratv/tests/support/mrp_device.rs:38`).

## Goals / Non-Goals

**Goals:**

- Over Companion, each `Key` sends the code that Apple gives its name.
- `press` and the new `click` send what the iPhone remote sends. `control_center` keeps code 19
  (D3).
- Every exit path of `press` keeps the rule of ADR 0033: a pressed key is released, and no
  release is sent without a press.
- A `press` allocates no more than today.

**Non-Goals:**

- The non-goals of proposal.md.
- A change to what `Ok` means over MRP: the device does not answer MRP button events.
- A new error value. `click` uses the errors that `press` and `request` give today.

## Order

This change is number 2 of the changes that follow ADR 0045. `companion-session-as-iphone-remote`
(number 1) is implemented and archived before it.

- Change 1 modifies no requirement that this change modifies. The MODIFIED requirements here
  are: in `keys-and-touch` "Each key maps to the buttons of the protocols", "Keys are sent with
  the HID values of each protocol", "Keys are sent the same for every app", "A press is a down
  and an up event",
  "Ok means queued when the device does not answer", "Hold keeps a key down for a time" and "Every Screensaver key event
  over Companion is only queued"; in `apple-tv-handle` "Keys use Companion, else MRP"; in
  `device-services` "Turn off records the start of the sleep".
- Task 1.1 still compares each of them with the living specs before any code is written,
  because the living specs change when change 1 is archived.
- Change 1 changes the form of the error answer of the fake Companion device. The tests of this
  change that need an error answer to a key event use the plain helper `error_response`
  (`companion_device.rs:582`) in the form that it has after change 1.
- This change does not modify `error-model`. `Error::is_not_sent` keeps its plain meaning for a
  press: the two events are sent together or not at all (D4).
- The new requirement "A Menu click ends the Companion Siri session" (`siri-voice-input`) points
  to the living requirement "A Menu key ends the Companion Siri session", which change 1
  modifies. It repeats none of its conditions, so it follows the text that is in force.

## Decisions

The maintainer decided on 2026-12-24 to follow the iPhone remote for the keys, and decided the
points of D1 to D5 that had more than one answer.

### D1. Key codes 15 to 19 get Apple's meaning

- `HidCommand`: 15 `PageUp`, 16 `PageDown`, 17 `Guide`, 18 `Mute`, 19 `Power`.
  `ChannelIncrement` and `ChannelDecrement` are removed.
- `Key`: `PageUp` sends 15 and `PageDown` sends 16. New `Key::Mute` (18) and `Key::Power` (19).
  `ChannelUp` and `ChannelDown` are removed.
- `Key::Power` is a public key (decided). It has no MRP button, so it is Companion only, as
  `Key::PageUp`. On tvOS 27.3 a press of code 19 opened Control Center, a hold of 2 s put the
  device to sleep, and a press while asleep woke it (row 4). A wake by this key is not seen in
  the power state that ratv reports. `turn_on` and `turn_off` do not change; they are the calls
  that track the power state. `control_center` presses `Key::Power` (D3).
- ratv sends each key in every state. The iPhone shows the Mute button only while the media
  control flags have the volume bit, and the Power button only for some devices. The rustdoc
  of `Key::Mute` and `Key::Power` says so. The device decides
  what the key does.
- The rustdoc of `Key::Mute` also says that code 18 muted the content on the test device, and
  the rustdoc of `Key::Power` says what code 19 did there (row 4) and that `turn_on` and
  `turn_off` track the power state. Both get the result of the device test of this change
  (tasks.md, phase 8).
- A key with no visible effect on the test device stays (decided). `crates/ratv/README.md`
  names the result for each of the codes 15, 16, 18 and 19 under "Notes about the Apple TV".
  "No visible effect" is weak proof for these keys, because the iPhone shows two of them only
  in some states.

This is a **BREAKING** change. `Key::PageUp` and `Key::PageDown` still compile and send another
code. `CHANGELOG.md` says so in the first line of its entry.

Results of the test device with tvOS 27.3 (2026-12-24; each code sent as raw `_hidC` down and
up):

- 15 and 16: nothing showed while a video played.
- 17: the guide showed.
- 18: the content was muted.
- 19: Control Center opened, and the device did not go to sleep. Held for 2 s: the device went
  to sleep 0.8 s after the down event. Pressed while asleep: the device woke, and the power
  state that ratv reports still said Asleep 5 s later.

An earlier result, written down under the old name `Key::PageUp` in `keys-and-touch` and
ADR 0019, says that code 18 did nothing.

Alternative: keep the old names as aliases. Not possible for `PageUp` and `PageDown`, because
the names stay and change their code. Rejected for the channel keys by the maintainer: Apple
has no channel codes.

Edge cases:

- A key call with `Key::Power`, `Key::PageUp` or `Key::PageDown` on a handle without Companion
  fails with `Error::NotConnected(Protocol::Companion)`, as `Key::Guide` does today
  (`apple_tv.rs:750`).
- All other cases (a closed connection, no answer, a full outbox, two calls at once) are the
  ones of the key call that is used; the key code changes nothing there.

Result of the last device test (AppleTV18,1, tvOS 27.3, 2026-12-25; tasks.md 8.2):

- `press(Key::PageDown)` and `press(Key::PageUp)` (16 and 15) with the focus in a list: nothing
  showed.
- `press(Key::Mute)` (18), two times while an app played sound: muted, then not muted.
- `press(Key::Mute)` on a handle with only MRP, two times: muted, then not muted.
- Code 19: see D3. The hold and the press while asleep were not run again (row 4).

The oldest tvOS of a test device was not tested: the maintainer chose tvOS 27.3 only
(2026-12-25).

### D2. `Key::Mute` maps to the MRP button `Mute` only after a device test

The maintainer decided: `Key::Mute` uses Companion, and also the MRP button `Mute`, but only
when a test with a real Apple TV shows that the MRP button works. The MRP button exists today
(`hid.rs:27`, usage page 0x0C, usage 0xE2, `hid.rs:57`) and was never tested.

The test runs before the mapping is coded (tasks.md, phase 2). It needs no code of this change:
at `3be1bcb`, `mrp::Client::press(Button::Mute)` sends the MRP button (`mrp.rs:1155`),
`AppleTv::set_muted` sends the MRP mute command (`apple_tv.rs:1691`), `mrp::Client::volume`
gives the mute state, and `companion::Client::press(HidCommand::PageUp)` sends code 18. A guided
script sends each step and logs it with its time; the maintainer starts the run and says after
each step whether the sound stopped. The steps, while an app plays sound:

1. Log the MRP volume state (`muted`, `available`, `capabilities`).
2. Control: `set_muted(true)`, log the state, ask; `set_muted(false)`, log the state, ask.
3. MRP button `Mute`: press, log the state, ask; press again, log the state, ask.
4. Companion code 18: press, log the state, ask; press again, log the state, ask.

**The test passes** when in step 3 the first press mutes (the sound stops, or `muted` turns
true) and the second press ends the mute. Then:

- `Key::button` returns `Button::Mute` for `Key::Mute`, and `Key::Mute` uses Companion, else
  MRP, as every key with both mappings.
- The spec delta of `keys-and-touch` stays as it is written.

**The test fails** in every other case, also when step 2 shows that this setup cannot mute at
all: the mapping is added only when a test shows that it works. Then:

- `Key::Mute` is Companion only, as `Key::Power`.
- Task 2.2 changes the delta of `keys-and-touch` before any code is written:
  - In "Each key maps to the buttons of the protocols", the sentence about `Mute` and the list
    before it become: "`Guide`, `PageUp`, `PageDown`, `Mute`, `Power` and `Screensaver` map
    only to Companion."
  - The requirement "The Mute key over MRP" gets this text: "`Key::Mute` SHALL have no MRP
    button. The MRP button `Mute` did not mute the test device." Its scenarios are replaced by
    one: WHEN a handle with only MRP calls `press(Key::Mute)`, THEN the call fails with
    `Error::NotConnected(Protocol::Companion)` and nothing is sent.
- `crates/ratv/README.md` says under "Notes about the Apple TV" that the MRP button `Mute` did
  not mute, with the tvOS version.

Task 2.2 writes the result of each step into this section, in both cases.

Result of the test (AppleTV18,1, tvOS 27.3, 2026-12-25, a receiver that the Apple TV controls
over HDMI-CEC, an app played sound):
**passed**.

1. MRP volume state: `muted` unknown, `level` unknown, `available` true, `capabilities` 1 (only
   relative volume). The state did not change in any later step, so only the sound shows the
   result.
2. Control: `set_muted(true)` returned `Ok`, and the sound did not stop. `set_muted(false)`
   changed nothing. So the MRP mute command does not mute this setup.
3. MRP button `Mute`: the first press stopped the sound, and the second press brought it back.
4. Companion code 18: the first press stopped the sound, and the second press brought it back.

So `Key::button` returns `Button::Mute` for `Key::Mute`, and the spec delta stays as written.

### D3. `control_center` presses code 19

- `control_center` is `press(Key::Power)`: key down, then key up of code 19, with the `press`
  of D4 (decided). On the test device with tvOS 27.3 this press opened Control Center (row 4).
  As every key call, it ends the chain of seeks while paused (`apple_tv.rs:747`).
- It needs Companion, because `Key::Power` has no MRP button. The key route gives the errors of
  the living specs ("NotConnected names a protocol the handle has no client for"):
  - A handle without a Companion client: `Error::NotConnected(Protocol::Companion)`, nothing is
    sent (`apple_tv.rs:750`), also when MRP is open.
  - Companion has closed: `Error::Closed`, also when MRP is open (`apple_tv.rs:725`). Nothing
    goes over MRP.
- All other edge cases are the ones of a Companion `press` (D4): a full outbox, no answer, a
  dropped future, two calls at once.
- Named difference from the iPhone remote: the iPhone holds Home for 2.0 s (row 5). ratv keeps
  code 19, because it is proven on a device and the Home hold is not.
- Known risk: code 19 is Apple's Power key, and what it does can change between tvOS versions.
  The device test (tasks.md 8.2) runs `control_center` on tvOS 27.3 or later and on the oldest
  tvOS of a test device. On the oldest tvOS it also holds code 19 for about 2 s while the device
  is on, and presses it while the device sleeps; on tvOS 27.3 both are done (row 4). The
  results go into the rustdoc of `control_center` (the press) and of `Key::Power` (the hold and
  the press while asleep), as tasks.md 8.3 says.
- Known risk: a press of code 19 whose up event comes late acts as a hold and puts the device to
  sleep (on tvOS 27.3, 0.8 s after the down event). What keeps down and up together: the
  `press` of D4 queues both under one lock, and they leave the outbox in one batch, so ratv
  never waits between them. A delay on the network or in the device is not under the control of
  ratv.
- Known fact, no fix in this change: when a press of code 19 wakes the device, the power state
  that ratv reports does not change (it said Asleep 5 s after the wake on tvOS 27.3, because
  the device sent no `TVSystemStatus` event). So `control_center` can wake a sleeping device
  without a change of `power_state`. The rustdoc of `control_center` says so.

Alternative: hold Home for 2.0 s, as the iPhone remote does; this also works over MRP.
Rejected by the maintainer: code 19 is proven on tvOS 27.3, and the Home hold is not.

Result of the last device test (AppleTV18,1, tvOS 27.3, 2026-12-25; tasks.md 8.2):
`control_center` opened Control Center, the device stayed on, and the reported power state
stayed `Awake`. Not tested on an older tvOS (maintainer choice, 2026-12-25); so the hold of
code 19 and the press while asleep have results for tvOS 27.3 only (row 4).

### D4. `press` does not wait between down and up

- `companion::Client::press` queues the down request and the up request together, both or
  neither, under one lock of the outbox, as the two Siri key requests are queued today
  (`client.rs:1147`). It then waits for both answers with a private call for the pair.
- The up request skips the outbox size limit only as part of this pair: the limit is checked
  for the down request.
- Both waits share one deadline, `timeout` from the call.
- The two requests always leave the outbox together. The background task takes the whole
  outbox as one batch (`client.rs:2088`), and a request can be removed from the outbox only
  while its batch is not taken (`crates/ratv/src/link.rs:144`). Both requests are queued under
  one lock, so they are in the same batch. So the state "the down request was sent and the up
  request is still in the outbox" does not exist, and `press` needs no rule for it. This
  rests on the outbox being sent as one batch: a change that sends the outbox message by
  message must add a rule for that state (ADR 0033).
- Before the requests leave the outbox, the call can fail in four ways. Then the device gets
  no event of the key, and `Error::is_not_sent` is true with its plain meaning (`error-model`):
  - The connection is closed at the call: `Error::Closed`, nothing queued (`client.rs:1160`).
  - The outbox is over its limit at the call: neither is queued, `Error::QueueFull`.
  - Both requests are still in the outbox at the deadline: both are removed, and the call
    fails with `Error::SendTimeout`. This does not count as a silent timeout, as for any
    request (`client.rs:1100`).
    - At the deadline the call takes the lock of the outbox one time and removes both
      requests under it (`client.rs:429`). They are in the same batch, so one check decides
      both: both are removed (`Error::SendTimeout`), or the batch is taken and neither is
      removed (result 3 or 4 below).
    - `wait_reply` (`client.rs:1063`) and `reply_timed_out` (`client.rs:1100`) are not used as
      they are for the pair: they take the lock for one request at a time, and the
      background task can take the batch between the two removes. The device would then get
      one event of the key without the other.
    - The close path needs no such change. When a wait ends because the connection closed,
      the background task has ended and takes nothing more from the outbox, so
      `reply_closed` (`client.rs:1089`) gives the same answer for both requests.
  - The connection closes while both are still in the outbox: `Error::Closed`
    (`client.rs:1089`).
- After the requests left the outbox, the call waits until both are answered, the connection
  closes or the deadline passes. The result is the first of these that holds:
  1. The device answered the down request with an error: that error. The call still waits
     for the up answer, within the same deadline, before it returns.
  2. The connection closed during the call: `Error::Disconnected` (`client.rs:1089`).
  3. The down request got no answer by the deadline: `Error::NoAnswer`.
  4. Else the result of the up request: its error answer, `Error::NoAnswer` when it got no
     answer by the deadline, or `Ok`.
- Only `Error::NoAnswer` (results 3 and 4) counts toward `max_silent_timeouts`, and one call
  counts one time at most, as the two Siri key requests do.
- The future is dropped after the queue: both stay queued, so the key is released. No guard
  is needed for the up request.
- Two `press` calls at once: each pair is queued under one lock, so the pairs do not mix.
- `Key::Screensaver` and `HidCommand::Screensaver`: both events are queued and not answered, as
  today.
- A press of Menu still ends a held Siri session first (`client.rs:1331`). The sleep start rule
  of `press` for `Sleep` and `Wake` does not change (`client.rs:461`).
- `AppleTv::press` over MRP does not change (`mrp.rs:1155`).

`hold`, `button_down`, `button`, `key` and `double_tap` do not change. `double_tap` already
queues its four events before it waits (`client.rs:1401`).

Alternative: send the up request when the down answer comes, as today. Rejected: it is the
difference of row 6, and a device that answers late holds the key down for that time.

Result of the last device test (AppleTV18,1, tvOS 27.3, 2026-12-25; tasks.md 8.2):

- Each call returned `Ok`.
- Arrows: 5 presses of Right and then 5 of Left, 4 rounds (20 presses of each key), with 0.4 s
  between two presses; the same with Down and Up. The focus moved 5 steps each way and ended
  on the item where it started. So no arrow press was lost.
- Select, 20 presses: the item reacted each time.
- Not tested on an older tvOS (maintainer choice, 2026-12-25).

### D5. `click` sends one message

- New `companion::Client::click(command)`: one `HidClick` request (`message.rs:367`), then a
  wait for its answer. It is a normal request (`client.rs:829`), so:
  - A closed connection: `Error::Closed`. A full outbox: `Error::QueueFull`. Not written
    within `timeout`: `Error::SendTimeout`. In these three cases nothing was sent.
  - No answer within `timeout`: `Error::NoAnswer`, counted toward `max_silent_timeouts`.
  - A dropped future: the request may still be sent.
  - Two clicks at once: two requests, in queue order.
- It needs no release: the device makes key down and key up from it. So no guard is kept, and
  a failed or dropped click queues nothing.
- A click of `Screensaver` is only queued, as a press of it: the device does not answer that
  code. `Ok` means only that the message was queued, and the call cannot fail with
  `Error::NoAnswer` or count as a silent timeout.
- A click of `Sleep` or `Wake` that works sets or clears the sleep start as a press of that
  key does (`client.rs:461`). So `turn_on` right after a click of `Sleep` waits as it does
  after a press of `Sleep`. A click that fails changes nothing.
- A click of Menu counts as a Menu key down for a held Siri session of the connection:
  `_siriStop` is sent before the click, as `button` does for the key down (`client.rs:1331`).
  The session is ended also when the click then fails, as for a Menu press.
- New `AppleTv::click(key)` (decided): it picks its protocol as `press` does
  (`apple_tv.rs:746`). Over Companion it calls `companion::Client::click`. Over MRP it calls
  `mrp::Client::press` (`mrp.rs:1155`), because MRP has no click with one message.
  - A key without a Companion code (`Key::TopMenu`) goes over MRP. On a handle without an MRP
    client the call fails with `Error::NotConnected(Protocol::Mrp)`, as `press` does
    (`apple_tv.rs:752`).
  - A Companion-only key on a handle without Companion fails with
    `Error::NotConnected(Protocol::Companion)` (`apple_tv.rs:750`).
  - Over MRP, `Ok` means only that the two events were queued. A `Sleep` or `Wake` click over
    MRP does not change the sleep start, and a Menu click over MRP sends no `_siriStop`: both
    rules are about the Companion connection, as for `press`.

Alternatives for `AppleTv::click`: Companion only; or an `Error::InvalidArgument` for a key
without a Companion code. Both rejected by the maintainer: `click` acts as `press` does, with
no new error value.

Result of the last device test (AppleTV18,1, tvOS 27.3, 2026-12-25; tasks.md 8.2):

- `click` of PlayPause, of the left arrow, of Select and of Home: each returned `Ok` and acted
  one time, as one press of the key (the video paused; the video went back; the playback info
  showed; the Home Screen showed).
- `click(Key::TopMenu)`, which goes over MRP: the app went to the Home Screen.
- Not tested on an older tvOS (maintainer choice, 2026-12-25).

## Public API

`ratv`:

```rust
// ratv::Key: BREAKING. `Key` is non-exhaustive.
pub enum Key {
    // ...
    PageUp,   // sends 15 (18 at `3be1bcb`)
    PageDown, // sends 16 (19 at `3be1bcb`)
    Mute,     // new, 18; also the MRP button `Mute` when the device test of D2 passes
    Power,    // new, 19, Companion only
    // ChannelUp and ChannelDown are removed
}

impl AppleTv {
    /// Clicks a key with one message over Companion, else presses it over MRP.
    pub async fn click(&self, key: Key) -> Result<(), Error>;   // new
    pub async fn control_center(&self) -> Result<(), Error>;    // same signature, presses `Key::Power`
    pub async fn press(&self, key: Key) -> Result<(), Error>;   // same signature, no wait over Companion
}

impl companion::Client {
    /// Clicks a button with one message: `_hidC` with `_hBtS` 0.
    pub async fn click(&self, command: HidCommand) -> Result<(), Error>;  // new
    pub async fn press(&self, command: HidCommand) -> Result<(), Error>;  // same signature
}
```

```rust
tv.press(Key::Mute).await?;      // `_hidC` 18 down and up, queued together
tv.click(Key::Home).await?;      // one `_hidC` 7 with `_hBtS` 0
tv.control_center().await?;      // `_hidC` 19 down and up, over Companion only
tv.hold(Key::Power, Duration::from_secs(2)).await?; // slept the device on tvOS 27.3
```

`ratv-companion` (`ratv_companion::message`):

```rust
// BREAKING: the names of 15, 16, 18 and 19; the channel codes are removed.
pub enum HidCommand { /* 1 to 14 as today */ PageUp = 15, PageDown = 16, Guide = 17, Mute = 18, Power = 19 }
```

`HidClick` exists and does not change. No new error value, no new type. `Key` and `HidCommand`
are enums (ADR 0040).

Breaking: the removed names, and the new codes of `PageUp` and `PageDown` in `Key` and
`HidCommand`. Not breaking, with a behavior change: `press` (no wait between down and up). `control_center`
sends the same code as at `3be1bcb`, with the `press` of D4.

## Bounds

- `press`: one deadline of `timeout` for both answers. Two waiting entries per call.
- `press`: the up request skips the outbox size limit, as releases do today. The outbox can
  grow past 1 MiB by the size of one key event per call.
- `click`: one request with the limit `timeout`. It does not skip the outbox limit.
- `control_center`: the bounds of `press`.
- No new queue, buffer or task.

## Hot paths

- A key message is a hot path: a caller can send many per second. `press` has two waiting
  entries at the same time, where it had one after the other. New allocation test: a `press`
  call after the first one allocates no more than a `press` call at `3be1bcb`. Task 5.1 adds
  the test before `press` is changed and writes the measured count into the test as the limit.
  Each measured call asserts that the device got both events of a key that differs from the
  call before (ADR 0037).
- `click` is one request: it allocates what `button` allocates. No own test.

## Risks / Trade-offs

Failure Mode Analysis (the public API, the connection, hot paths):

- [`Key::PageUp` and `Key::PageDown` change their code without a compile error] →
  `CHANGELOG.md` marks it **BREAKING** and names both codes. The README lists the keys.
- [A caller opens Control Center with `Key::PageDown` and now sends Page Down] → The changelog
  entry names `control_center` as the call to use.
- [A caller uses `Key::Power` to wake the device and reads the power state] → The wake is not
  seen in the reported power state. The rustdoc of `Key::Power` and the README say so, and name
  `turn_on` and `turn_off` as the calls that track it.
- [The MRP button `Mute` is mapped though it does not work] → It is mapped only after the test
  of D2 passes; the test is the first device run of this change.
- [A press of code 19 whose up event comes late acts as a hold and puts the device to sleep] →
  The `press` of D4 queues down and up together, so ratv sends them at once (D3).
- [A wake by code 19 is not seen in the reported power state] → Named in D3 and in the rustdoc
  of `control_center`; no fix in this change.
- [Code 19 opens something else on another tvOS version] → Device test of `control_center` on
  tvOS 27.3 or later and on the oldest tvOS of a test device; the rustdoc names the tested tvOS
  versions and the results (D3).
- [`press` sends an up request for a down request that the device refused] → The iPhone does the
  same. The caller gets the error of the down request.
- [A key stays down] → The two requests are queued under one lock and leave the outbox as one
  batch, so the device gets both or neither; a test for each result of D4 (tasks.md 5.3).
- [A later change sends the outbox message by message, and a down request can then be sent
  without its up request] → D4 names the batch as the base of the rule, and the rustdoc of the
  private queue call of `press` says so too.
- [The device sees down and up of an arrow so close together that it drops the key] → It is
  what the iPhone sends. The device test presses each arrow and Select 20 times and counts the
  steps of the focus.
- [`press` allocates more, because two answers wait at the same time] → The allocation test of
  "Hot paths".
- [A click moves the focus two steps, or the device refuses `_hBtS` 0 for some keys] → A click
  of the left arrow moved the focus one step on the test device (tvOS 27.3). Device test of
  `click` with Select, Home, the left arrow and PlayPause. A key that the device
  refuses returns the error of the device; nothing is retried.
- [A click over MRP is two events and a caller expects one message] → The rustdoc of
  `AppleTv::click` says what is sent over each protocol.
- [The fake device differs from a real device] → It answers key events as a real device does
  and is reviewed like library code.

Trade-off: the source is a code read of one iOS version. The device tests are the check
(ADR 0045).

## Migration Plan

Verification target: unit tests in `ratv-companion` and `ratv`; tests against the fake
Companion device and the fake MRP device in `crates/ratv/tests`; the new allocation test of
`press`; tests with a real Apple TV. No fuzz target changes, because no parser changes. Built
with the feature sets of the project context; the code of `press` and `click` needs
`companion`, and the tests of `click` and `Key::Mute` over MRP and of `control_center` with only
MRP need `mrp`.

Checks on a real Apple TV (tvOS 27.3 or later; the maintainer starts each run of the guided
script, and the script sends the commands itself):

| Run | Check | When |
|-----|-------|------|
| 1 | The MRP button `Mute` (D2) | before the code of the mapping (tasks.md, phase 2) |
| 2 | Each of the codes 15, 16 and 18; `control_center` (code 19) on tvOS 27.3 or later and on the oldest tvOS of a test device; on the oldest tvOS only: code 19 held for about 2 s while on, and pressed while asleep, 10 s after `turn_off` (done on tvOS 27.3); `press` of each arrow and of Select, 20 times each; `click`; the `press` and `click` checks also on the oldest tvOS of a test device | last task before the commit (tasks.md, phase 8) |

The pull request names the Apple TV model and the tvOS version of each run.

Callers:

- `Key::ChannelUp` → `Key::PageUp`, `Key::ChannelDown` → `Key::PageDown` (the same codes, 15
  and 16).
- `Key::PageUp` at `3be1bcb` (code 18) → `Key::Mute`. `Key::PageDown` at `3be1bcb` (code 19) →
  `Key::Power`, or `control_center` when the caller wants Control Center.
- `HidCommand::ChannelIncrement` → `HidCommand::PageUp` (15), `HidCommand::ChannelDecrement` →
  `HidCommand::PageDown` (16).
- `HidCommand::PageUp` at `3be1bcb` (code 18) → `HidCommand::Mute`.
- `HidCommand::PageDown` at `3be1bcb` (code 19) → `HidCommand::Power`.

Rollback: revert the commit. No stored data changes.

## Open Questions

None. The maintainer decided each point on 2026-12-24. The one point that a device decides, the
MRP button of `Key::Mute`, has both outcomes in D2.
