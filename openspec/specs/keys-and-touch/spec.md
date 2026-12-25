# keys-and-touch Specification

## Purpose

Lets a caller send remote control keys and touch input to an Apple TV over Companion or MRP, and
makes sure that each pressed key and each touch is released again. Which protocol each key call
uses is in `apple-tv-handle`.

## Requirements

### Requirement: Each key maps to the buttons of the protocols
Each `Key` SHALL map to a Companion HID command, an MRP button, or both. `Up`, `Down`, `Left`,
`Right`, `Select`, `Menu`, `Home`, `PlayPause`, `VolumeUp`, `VolumeDown`, `Sleep`, `Wake` and `Siri`
map to both. `TopMenu` maps only to MRP. `Guide`, `PageUp`, `PageDown`, `Power` and `Screensaver`
map only to Companion. `Mute` maps to Companion; its MRP button is in "The Mute key over MRP".
`Key` SHALL have no channel keys.

#### Scenario: Guide over Companion
- **WHEN** `Key::Guide` is pressed over Companion
- **THEN** the device gets the Companion HID command `Guide`, code 17

#### Scenario: Channel keys
- **WHEN** code uses `Key::ChannelUp` or `Key::ChannelDown`
- **THEN** the code does not compile

### Requirement: Keys are sent with the HID values of each protocol
Over Companion, a key event SHALL be a `_hidC` request with the command code (`Up` 1 to `PlayPause`
14, `PageUp` 15, `PageDown` 16, `Guide` 17, `Mute` 18, `Power` 19) and the state in `_hBtS` (1 down,
2 up; 0 is in "A click is one message"). Over MRP, it SHALL be a `SendButtonEventMessage` with the
HID usage page and usage of the button and `button_down` set to true or false. `Sleep` is sent as
the MRP button `Suspend`, and `Wake` as `Wakeup`.

#### Scenario: Select over MRP
- **WHEN** `Key::Select` is pressed over MRP
- **THEN** the device gets a button event with usage page 0x01 and usage 0x89 and `button_down` true, then the same with `button_down` false

#### Scenario: Home over Companion
- **WHEN** `Key::Home` is pressed over Companion
- **THEN** the device gets `_hidC` with code 7 and `_hBtS` 1, then `_hidC` with code 7 and `_hBtS` 2

#### Scenario: Page up and page down
- **WHEN** `Key::PageUp` and then `Key::PageDown` are pressed over Companion
- **THEN** the device gets `_hidC` with code 15 down and up, then `_hidC` with code 16 down and up

#### Scenario: Mute and power
- **WHEN** `Key::Mute` and then `Key::Power` are pressed over Companion
- **THEN** the device gets `_hidC` with code 18 down and up, then `_hidC` with code 19 down and up

### Requirement: Keys are sent the same for every app
The library SHALL send each key in the same way for every app; the app decides what the key does.
What `TopMenu` does depends on the app: some apps go to the Home Screen, and some do nothing.
`Siri` starts Siri. `Mute` and `Power` are the keys of the mute button and the power button of
the iPhone remote, which shows them only in some states. On the test device with tvOS 27.3,
`Mute` muted the content; a press of `Power` opened Control Center, and a hold of 2 s put the
device to sleep.

#### Scenario: Top menu
- **WHEN** only MRP is open and the caller presses `Key::TopMenu`
- **THEN** the device gets the MRP button `TopMenu`, whatever app is in front

#### Scenario: Mute without the volume flag
- **WHEN** the media control flags of the device lack the volume bit and the caller presses `Key::Mute` over Companion
- **THEN** the device gets `_hidC` with code 18 down and up

### Requirement: A press is a down and an up event
`press` SHALL send the down event and then the up event of the key. Over Companion it SHALL queue
both together, so both are sent or neither, and SHALL NOT wait for the answer to the down event
before it sends the up event. It SHALL then wait for both answers; which result the call returns
is in "The result of a Companion press". `Key::Screensaver` is not answered by the device, so
its events are only queued.

#### Scenario: Screensaver over Companion
- **WHEN** the caller presses `Key::Screensaver`
- **THEN** the down and up events are queued and the call returns without waiting for an answer

#### Scenario: The device holds the down answer
- **WHEN** the caller presses `Key::Select` over Companion and the device does not answer the down event yet
- **THEN** the device has already received the up event

#### Scenario: The device refuses the down event
- **WHEN** the device answers the down event with an error and the up event without one
- **THEN** `press` returns the error of the down event

#### Scenario: The device refuses the up event
- **WHEN** the device answers the down event without an error and the up event with one
- **THEN** `press` returns the error of the up event

#### Scenario: Full outbox before a press
- **WHEN** the outbox is over 1 MiB and the caller presses `Key::Select` over Companion
- **THEN** the call fails with `Error::QueueFull` and the device gets no event of the key

#### Scenario: The down event is not written in time
- **WHEN** the down event of a Companion press is still in the outbox at the time limit of the call
- **THEN** the call fails with `Error::SendTimeout`, `Error::is_not_sent` is true, and the device gets neither the down event nor the up event, also when it reads again

#### Scenario: Press canceled after it was queued
- **WHEN** the future of a Companion press is dropped after both events were queued
- **THEN** the device gets the down event and the up event

### Requirement: A failed or dropped press releases its key
When `press` or `hold` fails after the down event may have been sent, or its future is dropped after
the down event, the up event SHALL be queued. When the down event was not sent
(`Error::is_not_sent`), no up event SHALL be sent.

#### Scenario: A press that was not written
- **WHEN** the down event of a press cannot be written to the connection
- **THEN** the call fails with an error for which `is_not_sent` is true, and no up event is sent

### Requirement: Ok means queued when the device does not answer
The device does not answer MRP button events and the Companion `Screensaver` button. So over MRP,
and for `Key::Screensaver` over Companion, `Ok` of `press`, `click`, `hold`, `key_down` and
`KeyHold::release` SHALL mean only that the events were queued. The same SHALL hold for `press`,
`click`, `hold`, `button_down` and `ButtonHold::release` of `companion::Client` with
`HidCommand::Screensaver`, and for every button call of `mrp::Client`.

#### Scenario: Press over MRP
- **WHEN** only MRP is open and the caller presses `Key::Select`
- **THEN** the call returns `Ok` once the down and up events are queued

#### Scenario: Click over MRP
- **WHEN** only MRP is open and the caller calls `click(Key::Select)`
- **THEN** the call returns `Ok` once the down and up events of the MRP button are queued

### Requirement: Double tap sends two clicks at once
`double_tap` SHALL send two presses of the key in a row. Over Companion, all four events SHALL be
queued before the call waits for an answer, so the device sees a double click. Over MRP, it SHALL be
two `press` calls, and `Ok` SHALL mean only that the events were queued. When the call fails, some
of the four events MAY already be sent, also with an error where `Error::is_not_sent` is true.
`app_switcher` SHALL be a double tap of `Key::Home`.

#### Scenario: App switcher
- **WHEN** the caller calls `app_switcher`
- **THEN** the device gets down, up, down and up events for `Home`

### Requirement: A double tap always releases the key
When a Companion double tap fails or its future is dropped, a guard SHALL queue one up event of the
key, unless the first down event was not sent (see "A double tap sends no release without a
press"). Over MRP, each of the two presses SHALL release its key as `press` does, so an up event
SHALL be queued when the future is dropped after a down event, and no up event SHALL be sent for a
down event that was not sent.

#### Scenario: Double tap canceled
- **WHEN** the future of a Companion `double_tap(Key::Select)` is dropped before the device answers the four events
- **THEN** an up event of `Select` is queued

#### Scenario: Double tap fails
- **WHEN** one of the four events of a Companion `double_tap` fails after the first down event was sent
- **THEN** the call returns the error and an up event of the key is queued

### Requirement: Hold keeps a key down for a time
`hold(key, duration)` SHALL press the key, wait for `duration` and release it. The release SHALL be
sent also when the future of the call is dropped during the wait. `context_menu` SHALL hold
`Key::Select` for 1 s. `control_center` SHALL press `Key::Power` (code 19); which protocol it
needs is in `apple-tv-handle`.

#### Scenario: Hold canceled
- **WHEN** the future of `hold(Key::Select, 5 s)` is dropped after 1 s
- **THEN** the up event of `Select` is queued at once

#### Scenario: Control Center
- **WHEN** the caller calls `control_center` over Companion
- **THEN** the device gets `_hidC` with code 19 and `_hBtS` 1, then `_hidC` with code 19 and `_hBtS` 2

#### Scenario: Control Center with a full outbox
- **WHEN** the outbox is over 1 MiB and the caller calls `control_center` over Companion
- **THEN** the call fails with `Error::QueueFull` and the device gets no event of code 19

### Requirement: A held key is a guard that always releases
`key_down` SHALL press a key and return a `KeyHold`. Its `release` SHALL send the up event over the
protocol of the press. Dropping a `KeyHold` without `release` SHALL queue the up event. If the press
was not sent (`Error::is_not_sent`), no up event SHALL be sent. If the future of `key_down` is
dropped, or a Companion press fails after it may have been sent, the up event SHALL be queued.

#### Scenario: Protocol of the press closed
- **WHEN** a key is pressed with `key_down` over Companion, Companion then closes while MRP stays open, and the caller calls `release`
- **THEN** no up event goes over MRP and `release` fails with `Error::Closed`

#### Scenario: Guard dropped
- **WHEN** a `KeyHold` is dropped without `release`
- **THEN** the up event of the key is queued

### Requirement: Each client has its own held button guard
`button_down` of `companion::Client` and of `mrp::Client` SHALL follow the rules of `key_down` for
one protocol and return a `ButtonHold`. Its `command` (Companion) or `button` (MRP) SHALL return the
held button.

#### Scenario: Held button
- **WHEN** the caller calls `companion::Client::button_down(HidCommand::Select)`
- **THEN** the returned `ButtonHold` has `command()` equal to `HidCommand::Select`

### Requirement: Releases skip the outbox limit
The up events sent by `press`, `tap`, `hold`, `KeyHold`, the `ButtonHold` of each client and the
drop guards SHALL be queued also when the outbox of the connection is over its limit. The release
at the end of `swipe` and of each stroke of `swipe_direction` SHALL also skip the limit. The
moves of a swipe SHALL NOT skip it.

#### Scenario: Full outbox
- **WHEN** the outbox is over 1 MiB and a held key is released
- **THEN** the up event is queued and no `Error::QueueFull` is returned for it

#### Scenario: A move that does not fit
- **WHEN** the outbox goes over 1 MiB after the press of a `swipe_direction` stroke was queued
- **THEN** the next move fails with `Error::QueueFull`, and the release of the stroke is still queued

### Requirement: Double tap releases and the outbox limit
The two up events of a Companion `double_tap` SHALL NOT skip the outbox limit, because they are
sent as `button` events; only the up event of its guard skips it. The up events of an MRP
`double_tap` SHALL skip the limit, because it uses `press`.

#### Scenario: Companion double tap fails
- **WHEN** a Companion `double_tap` fails after its first down event was sent
- **THEN** its guard queues one up event, also when the outbox is over 1 MiB

### Requirement: Low-level releases keep the outbox limit
Releases sent with `companion::Client::button` (`Up`), `mrp::Client::button` (`false`) or
`companion::Client::touch` (`Ended` or `Canceled`) SHALL NOT skip the outbox limit. The up event
of `key(key, false)` SHALL NOT skip the limit.

#### Scenario: Low-level button release with a full outbox
- **WHEN** the outbox is over 1 MiB and the caller calls `companion::Client::button` with `Up`
- **THEN** the call fails with `Error::QueueFull`

#### Scenario: Low-level touch release with a full outbox
- **WHEN** the outbox is over 1 MiB and the caller calls `companion::Client::touch` with `TouchPhase::Ended`
- **THEN** the call fails with `Error::QueueFull`

### Requirement: A held key keeps its connection open
A `KeyHold` and a client `ButtonHold` SHALL keep a clone of the client, so the connection of the key
stays open while the guard exists, also after all other clones are dropped. Both SHALL be `Send`.
`KeyHold::release` SHALL fail with `Error::Closed` if the connection closed. A Companion release
that was not sent in time (`Error::SendTimeout`) SHALL be queued again.

#### Scenario: Release after a close
- **WHEN** the connection of the press closes and the caller calls `KeyHold::release`
- **THEN** the call fails with `Error::Closed`

### Requirement: Separate key events
`key(key, down)` SHALL send one down or up event. Each call picks its protocol as `apple-tv-handle`
says for keys, so a down and its up can go over different protocols. Over MRP, `Ok` SHALL mean only
that the event was queued. `button` of `companion::Client` and of `mrp::Client` SHALL also send one
event.

#### Scenario: Down and up over different protocols
- **WHEN** the caller sends `key(Key::Up, true)` over Companion, Companion then closes while MRP stays open, and the caller sends `key(Key::Up, false)`
- **THEN** the up event goes over MRP

### Requirement: Touch events are not answered
`swipe`, `swipe_direction` and `companion::Client::touch` SHALL send Companion touch events
(`_hidT`). The device does not answer touch events, so `Ok` SHALL mean only that the events were
queued. A touch event SHALL be sent also when the device did not answer `_touchStart`. Which
protocol a call needs is in `apple-tv-handle`.

#### Scenario: Tap is queued
- **WHEN** Companion is open and the caller sends `TouchPhase::Began` and then `TouchPhase::Ended` at (0.5, 0.5) with `companion::Client::touch`
- **THEN** each call returns `Ok` once its touch event is queued, without waiting for an answer

#### Scenario: Swipe is queued
- **WHEN** Companion is open and the caller calls `swipe((0.2, 0.5), (0.8, 0.5), 48 ms)`
- **THEN** the call returns `Ok` once the touch events are queued, without waiting for an answer

#### Scenario: No answer to the touch start
- **WHEN** the device never answered `_touchStart` and the caller sends a touch event with `companion::Client::touch`
- **THEN** the call returns `Ok` and the device gets the `_hidT` event

### Requirement: Touch coordinates are limited
Touch coordinates SHALL range from 0.0 to 1.0. Each coordinate SHALL be limited to this range, NaN
SHALL be sent as 0.0, and the value SHALL be sent as a whole number on a touch area
of 1000 by 1000, cut toward zero as the iPhone remote does. `companion::Client::touch` SHALL send
one touch event with the given phase, and `Ok` SHALL mean only that the event was queued.

#### Scenario: Out of range
- **WHEN** the caller sends a touch event at (1.5, NaN)
- **THEN** the touch event has x 1000 and y 0

#### Scenario: A value between two whole numbers
- **WHEN** the caller sends a touch event at (0.9999, 0.0006)
- **THEN** the touch event has x 999 and y 0

### Requirement: Swipe moves in steps and ends at the target
`swipe(from, to, duration)` SHALL send a press at `from`, then one move every 16 ms, then a release
at `to` 16 ms after the last move. The number of moves SHALL be `duration` divided by 16 ms,
rounded down, at least one. The moves SHALL lie on the line from `from` to `to`, and the last move
SHALL be at `to`, so the finger is still when it is lifted.

#### Scenario: Swipe of 48 ms
- **WHEN** the caller swipes from (0.0, 0.0) to (1.0, 0.0) in 48 ms
- **THEN** the device gets a press, three moves of which the last is at x 1000, and a release at x 1000, each 16 ms after the one before

### Requirement: A touch is always lifted
When a swipe fails after the press was queued, or its future is dropped, a release SHALL be
queued at the last point that was sent. The release SHALL skip the outbox limit. When the press was
not sent, no release SHALL be sent. For `swipe_direction` this SHALL hold for the stroke that is
open: a stroke that was already released gets no second release.

#### Scenario: Swipe canceled
- **WHEN** the future of a swipe is dropped after two moves
- **THEN** a release at the point of the second move is queued

#### Scenario: Swipe by direction canceled in the second stroke
- **WHEN** the future of a `swipe_direction` call is dropped after the first move of its second stroke
- **THEN** one release at the point of that move is queued, and the first stroke gets no other release

#### Scenario: The press of a later stroke fails
- **WHEN** the first stroke of a `swipe_direction` call was released and the press of its second stroke fails with `Error::QueueFull`
- **THEN** the call fails with `Error::QueueFull`, and no touch event is sent after the release of the first stroke

#### Scenario: Full outbox before a swipe by direction
- **WHEN** the outbox is over 1 MiB and the caller calls `swipe_direction`
- **THEN** the call fails with `Error::QueueFull` and the device gets no touch event

### Requirement: Every Screensaver key event over Companion is only queued
`key`, `click` and `double_tap` of `AppleTv` with `Key::Screensaver` over Companion, and `button`,
`click` and `double_tap` of `companion::Client` with `HidCommand::Screensaver`, SHALL only queue
the events and SHALL NOT wait for an answer. `Ok` SHALL mean only that the events were queued.
These calls SHALL NOT fail with `Error::NoAnswer` and SHALL NOT count toward
`max_silent_timeouts`.

#### Scenario: Key down and up on an idle device
- **WHEN** `max_silent_timeouts` is 2, the device sends nothing, and the caller sends a down and an up event of `Key::Screensaver` with `key`
- **THEN** both calls return `Ok` without waiting for the request timeout, and the connection stays open

#### Scenario: Double tap of the Screensaver button
- **WHEN** the caller calls `companion::Client::double_tap` with `HidCommand::Screensaver`
- **THEN** the call returns `Ok` once the 4 events are queued, and the device gets down, up, down, up in this order

#### Scenario: Click of the Screensaver button
- **WHEN** `max_silent_timeouts` is 1, the device sends nothing, and the caller calls `companion::Client::click` with `HidCommand::Screensaver`
- **THEN** the call returns `Ok` once the `_hidC` message with `_hBtS` 0 is queued, and the connection stays open

### Requirement: A double tap sends no release without a press
When the first down event of a Companion `double_tap` fails with an error where
`Error::is_not_sent` is true, the guard SHALL NOT queue an up event.

#### Scenario: Outbox full before the double tap
- **WHEN** the outbox is over 1 MiB and the caller calls a Companion `double_tap`
- **THEN** the call fails with `Error::QueueFull` and the device gets no event of the key

### Requirement: Touch phases have fixed wire values
A Companion touch event SHALL carry its phase in `_tPh`, with the names and values of Apple: 1
for `TouchPhase::Began`, 2 for `TouchPhase::Moved`, 3 for `TouchPhase::Stationary`, 4 for
`TouchPhase::Ended` and 5 for `TouchPhase::Canceled`. `swipe` and `swipe_direction` SHALL send a
press as `Began`, a move as `Moved` and a release as `Ended`, as the iPhone remote does. They
SHALL NOT send `Stationary` or `Canceled`.

#### Scenario: A release
- **WHEN** the caller calls `companion::Client::touch` with `TouchPhase::Ended`
- **THEN** the touch event has `_tPh` 4

#### Scenario: A move of a swipe
- **WHEN** the caller calls `swipe` or `swipe_direction`
- **THEN** each move event has `_tPh` 2

#### Scenario: A canceled touch
- **WHEN** the caller calls `companion::Client::touch` with `TouchPhase::Canceled`
- **THEN** the touch event has `_tPh` 5

### Requirement: The Mute key over MRP
`Key::Mute` SHALL also map to the MRP button `Mute` (usage page 0x0C, usage 0xE2). Like every
key with both mappings it SHALL use Companion, else MRP, as `apple-tv-handle` says.

#### Scenario: Mute with only MRP
- **WHEN** a handle with only MRP calls `press(Key::Mute)`
- **THEN** the device gets a button event with usage page 0x0C and usage 0xE2 and `button_down` true, then the same with `button_down` false

#### Scenario: Mute with both protocols open
- **WHEN** both protocols are open and the caller calls `press(Key::Mute)`
- **THEN** the device gets `_hidC` with code 18 down and up, and no MRP button event

### Requirement: A press has one time limit
The two answers of a Companion `press` SHALL share one time limit: `timeout`, counted from the
time of the call. When the device answers neither event, the call SHALL fail
with `Error::NoAnswer` after one `timeout`. A press with another result SHALL NOT count toward
`max_silent_timeouts`. A press that fails with `Error::NoAnswer` SHALL count one time at most,
and only when the rule of `companion-connection` for a silent timeout holds.

#### Scenario: The device answers nothing
- **WHEN** `timeout` is 100 ms, `max_silent_timeouts` is 2, the device reads but answers nothing, and the caller presses `Key::Select` over Companion
- **THEN** the call fails with `Error::NoAnswer` after 100 ms, the device got the down and the up event, and the connection stays open

#### Scenario: Only the up event is not answered
- **WHEN** the device answers the down event without an error and never answers the up event
- **THEN** the call fails with `Error::NoAnswer` when `timeout` has passed since the call

### Requirement: The events of two presses do not mix
The down event and the up event of a Companion `press` SHALL be queued as one unit: no other
message of the connection SHALL be sent between them. When two `press` calls run at the same
time on one connection, the device SHALL get the down and the up event of one call before the
events of the other.

#### Scenario: Two presses at the same time
- **WHEN** a press of `Key::Up` and a press of `Key::Down` are started over one Companion connection before the device answers any event
- **THEN** the device gets down and up of `Up` and then down and up of `Down`, and never two down events in a row

### Requirement: A press on a closed connection
A Companion `press` on a closed connection SHALL fail with `Error::Closed` and SHALL queue
nothing. When the connection closes while the call waits, the call SHALL fail with
`Error::Closed` if its two events were still in the outbox, and with `Error::Disconnected` if
they had left the outbox, unless the down event was answered with an error (see "The result of a
Companion press").

#### Scenario: Press after a close
- **WHEN** the caller calls `close` and then presses `Key::Select` over Companion
- **THEN** the call fails with `Error::Closed` and the device gets no event of the key

#### Scenario: The device closes while the press waits
- **WHEN** the device got the down event of a press and closes the connection without an answer
- **THEN** the call fails with `Error::Disconnected`

#### Scenario: The connection closes before the events are written
- **WHEN** the device does not read, the two events of a press are still in the outbox, and the connection closes
- **THEN** the call fails with `Error::Closed`, and the device got no event of the key

### Requirement: The result of a Companion press
After the two events of a Companion `press` left the outbox, the call SHALL return the first of
these that holds: (1) the error answer to the down event; (2) `Error::Disconnected` when the
connection closed before both answers came; (3) `Error::NoAnswer` when the down event got no answer in
time; (4) the result of the up event: its error answer, `Error::NoAnswer`, or `Ok`.

#### Scenario: Both events are refused
- **WHEN** the device answers the down event and the up event of a press with an error each
- **THEN** the call returns the error of the down event

#### Scenario: The down event is refused and the connection closes
- **WHEN** the device answers the down event of a press with an error and then closes the connection before it answers the up event
- **THEN** the call returns the error of the down event

#### Scenario: Only the down event is not answered
- **WHEN** the device answers the up event of a press with an error and never answers the down event
- **THEN** the call fails with `Error::NoAnswer` when `timeout` has passed since the call

#### Scenario: Only the up event is refused
- **WHEN** the device answers the down event without an error and the up event with an error
- **THEN** the call returns the error of the up event

### Requirement: A click is one message
`click` over Companion SHALL send one `_hidC` request with the command code and `_hBtS` 0, and
wait for its answer. The device makes the key down and the key up from it, so the library SHALL
send no release after it, also when the call fails or its future is dropped. A click of
`Screensaver` is only queued, as its other key events. Two clicks at the same time are two
requests, sent in the order in which they were queued.

#### Scenario: Click of Home
- **WHEN** the caller calls `click` with the Home key over Companion
- **THEN** the device gets one `_hidC` with code 7 and `_hBtS` 0, and no other `_hidC` message

#### Scenario: The device refuses the click
- **WHEN** the device answers the click with an error
- **THEN** the call returns that error, and the device gets no `_hidC` message with `_hBtS` 2

#### Scenario: Click canceled
- **WHEN** the future of a Companion click is dropped before the device answers
- **THEN** the device gets no `_hidC` message with `_hBtS` 2 for the key

#### Scenario: Two clicks at the same time
- **WHEN** one task calls `click` with the Up key and then `click` with the Down key over one Companion connection, without a wait for the first answer
- **THEN** the device gets `_hidC` with code 1 and `_hBtS` 0, then `_hidC` with code 2 and `_hBtS` 0

### Requirement: A click fails as a request does
A Companion `click` SHALL fail as any request of the connection: with `Error::Closed` on a
closed connection, with `Error::QueueFull` when the outbox is over its limit, with
`Error::SendTimeout` when it was not written within `timeout`, and with `Error::NoAnswer` when
the device does not answer within `timeout`. In the first three cases nothing was sent. The
last case SHALL count toward `max_silent_timeouts`.

#### Scenario: Click with a full outbox
- **WHEN** the outbox is over 1 MiB and the caller calls `click` with the Select key over Companion
- **THEN** the call fails with `Error::QueueFull` and the device gets no `_hidC` message

#### Scenario: Click without an answer
- **WHEN** `max_silent_timeouts` is 1, the device sends nothing, and the caller calls `click` with the Select key over Companion
- **THEN** the call fails with `Error::NoAnswer` and the connection closes

#### Scenario: Click after a close
- **WHEN** the caller calls `close` and then `click` with the Select key over Companion
- **THEN** the call fails with `Error::Closed`

### Requirement: A click over MRP is a press
`AppleTv::click` SHALL pick its protocol as `press` does (see `apple-tv-handle`). MRP has no
click with one message, so over MRP the call SHALL send the down event and the up event of the
MRP button, as `press` does. A key without a Companion command (`Key::TopMenu`) SHALL so go over
MRP, and SHALL fail with `Error::NotConnected(Protocol::Mrp)` on a handle without an MRP client.

#### Scenario: Click of a key that Companion lacks
- **WHEN** a handle with both protocols open calls `click(Key::TopMenu)`
- **THEN** the device gets the MRP button `TopMenu` down and up, and no `_hidC` message

#### Scenario: Click of a key that Companion lacks, without MRP
- **WHEN** a handle with only Companion calls `click(Key::TopMenu)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Mrp)` and nothing is sent

#### Scenario: Click with only MRP
- **WHEN** a handle with only MRP calls `click(Key::Home)`
- **THEN** the device gets the MRP button `Home` down and up

### Requirement: A tap presses Select
`tap` SHALL take no coordinates. It SHALL send the Select key down and up over Companion, as a
Companion `press` of Select does, and SHALL send no touch event. Its result, its errors and its
release rules SHALL be the ones of that `press`: `Ok` means that the device answered both key
events.

#### Scenario: Tap
- **WHEN** the caller calls `tap`
- **THEN** the device gets `_hidC` with code 6 and `_hBtS` 1, then `_hidC` with code 6 and `_hBtS` 2, and no `_hidT` event

#### Scenario: Full outbox before a tap
- **WHEN** the outbox is over 1 MiB and the caller calls `tap`
- **THEN** the call fails with `Error::QueueFull` and the device gets no key event and no touch event

### Requirement: A swipe by direction starts at a fixed point
`swipe_direction(direction, distance, duration)` SHALL start each stroke with a press at the start
point of the direction, as the iPhone remote does: (0.2, 0.5) for right, (0.8, 0.5) for left,
(0.5, 0.2) for down and (0.5, 0.8) for up. It SHALL then send its moves toward the edge, and
a release at the point of the last move. `distance` is in units of the touch area: 1.0 is its
full width or height. The times are in "The timing of a swipe by direction".

#### Scenario: A short swipe to the left
- **WHEN** the caller calls `swipe_direction` to the left with distance 0.6 and duration 48 ms
- **THEN** the device gets a press at (800, 500), moves at (600, 500), (400, 500) and (200, 500), and a release at (200, 500), and the call takes 48 ms

#### Scenario: A short swipe up
- **WHEN** the caller calls `swipe_direction` up with distance 0.6 and duration 48 ms
- **THEN** the device gets a press at (500, 800), moves at (500, 600), (500, 400) and (500, 200), and a release at (500, 200)

### Requirement: A long swipe by direction is split into strokes
`swipe_direction` SHALL count the distance in whole units of the 1000 by 1000 touch area, cut
toward zero. A stroke SHALL cover the 800 units to the edge, and the last stroke the rest. After
the last move of a stroke the library SHALL send the release at that point and, when distance
is left, a new press at the start point. No stroke SHALL be empty. `distance` SHALL be limited
to 0.0 to 8.0; NaN SHALL count as 0.0. A distance of 0 units SHALL send nothing and return `Ok`.

#### Scenario: Two strokes
- **WHEN** the caller calls `swipe_direction` to the right with distance 1.2 and duration 96 ms
- **THEN** the device gets a press at (200, 500), moves at (400, 500), (600, 500), (800, 500) and (1000, 500), a release at (1000, 500), a press at (200, 500), moves at (400, 500) and (600, 500), and a release at (600, 500), and the call takes 96 ms

#### Scenario: A distance that ends at the edge
- **WHEN** the caller calls `swipe_direction` to the right with distance 0.8 and duration 32 ms
- **THEN** the device gets a press at (200, 500), moves at (600, 500) and (1000, 500), a release at (1000, 500), and no other touch event, and the call takes 32 ms

#### Scenario: A distance above the limit
- **WHEN** the caller calls `swipe_direction` to the right with distance 20.0 and duration 160 ms
- **THEN** the device gets the touch events of a call with distance 8.0: ten strokes, each with a press at (200, 500), one move at (1000, 500) and a release at (1000, 500)

#### Scenario: A distance below one unit
- **WHEN** the caller calls `swipe_direction` with distance 0.0009 and duration 48 ms
- **THEN** the call returns `Ok` and no touch event is sent

#### Scenario: No distance
- **WHEN** the caller calls `swipe_direction` with distance NaN, or with a distance below 0.0, and duration 48 ms
- **THEN** the call returns `Ok` and no touch event is sent

### Requirement: The moves of a swipe by direction follow the duration
`swipe_direction` SHALL send `duration` divided by 16 ms moves, rounded down, and at least as
many moves as strokes. The moves SHALL be spread over the strokes by distance: at the end of a
stroke, the library SHALL have sent the number of moves times the distance covered so far,
divided by the whole distance, rounded down. Move `j` of the `m` moves of a stroke SHALL be at
the length of the stroke times `j` divided by `m` from the start point, rounded down.

#### Scenario: Fewer 16 ms steps than strokes
- **WHEN** the caller calls `swipe_direction` to the right with distance 8.0 and duration 16 ms
- **THEN** the device gets, ten times, a press at (200, 500), one move at (1000, 500) and a release at (1000, 500), and the call takes 160 ms

#### Scenario: A duration of zero
- **WHEN** the caller calls `swipe_direction` to the left with distance 0.6 and duration 0 ms
- **THEN** the device gets a press at (800, 500), one move at (200, 500) and a release at (200, 500), and the call takes 16 ms

### Requirement: The timing of a swipe by direction
In `swipe_direction`, the first move of a stroke SHALL come 16 ms after its press, and each
later move 16 ms after the move before it. The release SHALL be sent with no wait after the
last move of the stroke, and the press of the next stroke with no wait after that release, as
the iPhone remote does when a finger lifts or a stroke starts again. This differs from `swipe`,
which rests 16 ms before its release. The call SHALL take the number of moves times 16 ms.

#### Scenario: The times of two strokes
- **WHEN** the caller calls `swipe_direction` to the right with distance 1.2 and duration 96 ms
- **THEN** the moves of the first stroke come 16, 32, 48 and 64 ms after the call, its release and the second press also come 64 ms after the call, the moves of the second stroke come at 80 and 96 ms, the last release comes at 96 ms, and the call returns then

### Requirement: SwipeDirection can get new directions
`SwipeDirection` SHALL name the directions `Up`, `Down`, `Left` and `Right`. It SHALL be
`#[non_exhaustive]`, so a new direction is not a breaking change, and a `match` on
`SwipeDirection` outside the crate needs a wildcard arm.

#### Scenario: Match without a wildcard arm
- **WHEN** code outside the crate matches `SwipeDirection` with arms for the four directions only
- **THEN** the code does not compile

### Requirement: The touch time does not start again with a connection
The `_ns` of a touch event SHALL be the time in nanoseconds since the library first used its
touch clock in the process. The clock SHALL NOT go back, and SHALL NOT start again when a new
connection is made. This is a named difference: the iPhone remote sends the time since its boot.

#### Scenario: A second connection
- **WHEN** a process sends a touch event, connects again, and sends a touch event on the new connection
- **THEN** the `_ns` of the second event is not smaller than the `_ns` of the first
