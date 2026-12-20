# keys-and-touch Specification

## Purpose

Lets a caller send remote control keys and touch input to an Apple TV over Companion or MRP, and
makes sure that each pressed key and each touch is released again. Which protocol each key call
uses is in `apple-tv-handle`.

## Requirements

### Requirement: Each key maps to the buttons of the protocols
Each `Key` SHALL map to a Companion HID command, an MRP button, or both. `Up`, `Down`, `Left`,
`Right`, `Select`, `Menu`, `Home`, `PlayPause`, `VolumeUp`, `VolumeDown`, `Sleep`, `Wake` and `Siri`
map to both. `TopMenu` maps only to MRP. `Guide`, `PageUp`, `PageDown`, `Screensaver`, `ChannelUp`
and `ChannelDown` map only to Companion.

#### Scenario: Guide over Companion
- **WHEN** `Key::Guide` is pressed over Companion
- **THEN** the device gets the Companion HID command `Guide`, code 17

### Requirement: Keys are sent with the HID values of each protocol
Over Companion, a key event SHALL be a `_hidC` request with the command code (`Up` 1 to
`PageDown` 19, `ChannelUp` 15, `ChannelDown` 16) and the state in `_hBtS` (1 down, 2 up). Over MRP,
it SHALL be a `SendButtonEventMessage` with the HID usage page and usage of the button and
`button_down` set to true or false. `Sleep` is sent as the MRP button `Suspend`, and `Wake` as
`Wakeup`.

#### Scenario: Select over MRP
- **WHEN** `Key::Select` is pressed over MRP
- **THEN** the device gets a button event with usage page 0x01 and usage 0x89 and `button_down` true, then the same with `button_down` false

#### Scenario: Home over Companion
- **WHEN** `Key::Home` is pressed over Companion
- **THEN** the device gets `_hidC` with code 7 and `_hBtS` 1, then `_hidC` with code 7 and `_hBtS` 2

### Requirement: Keys are sent the same for every app
The library SHALL send each key in the same way for every app; the app decides what the key does.
What `TopMenu` does depends on the app: some apps go to the Home Screen, and some do nothing.
`PageDown` opens Control Center, and `Siri` starts Siri. `PageUp` did nothing on the test device.

#### Scenario: Top menu
- **WHEN** only MRP is open and the caller presses `Key::TopMenu`
- **THEN** the device gets the MRP button `TopMenu`, whatever app is in front

### Requirement: A press is a down and an up event
`press` SHALL send the down event and then the up event of the key. Over Companion it SHALL wait for
the answer to each, except for `Key::Screensaver`, which the device does not answer.

#### Scenario: Screensaver over Companion
- **WHEN** the caller presses `Key::Screensaver`
- **THEN** the down and up events are queued and the call returns without waiting for an answer

### Requirement: A failed or dropped press releases its key
When `press` or `hold` fails after the down event may have been sent, or its future is dropped after
the down event, the up event SHALL be queued. When the down event was not sent
(`Error::is_not_sent`), no up event SHALL be sent.

#### Scenario: A press that was not written
- **WHEN** the down event of a press cannot be written to the connection
- **THEN** the call fails with an error for which `is_not_sent` is true, and no up event is sent

### Requirement: Ok means queued when the device does not answer
The device does not answer MRP button events and the Companion `Screensaver` button. So over MRP,
and for `Key::Screensaver` over Companion, `Ok` of `press`, `hold`, `key_down` and
`KeyHold::release` SHALL mean only that the events were queued. The same SHALL hold for `press`,
`hold`, `button_down` and `ButtonHold::release` of `companion::Client` with
`HidCommand::Screensaver`, and for every button call of `mrp::Client`.

#### Scenario: Press over MRP
- **WHEN** only MRP is open and the caller presses `Key::Select`
- **THEN** the call returns `Ok` once the down and up events are queued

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
`Key::Select` for 1 s. `control_center` SHALL press `Key::PageDown`; which protocol it needs is
in `apple-tv-handle`.

#### Scenario: Hold canceled
- **WHEN** the future of `hold(Key::Select, 5 s)` is dropped after 1 s
- **THEN** the up event of `Select` is queued at once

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
The up events sent by `press`, `hold`, `KeyHold`, the `ButtonHold` of each client and the drop
guards SHALL be queued also when the outbox of the connection is over its limit. The release at the
end of `swipe` and of `tap` SHALL also skip the limit. The moves of a swipe SHALL NOT skip it.

#### Scenario: Full outbox
- **WHEN** the outbox is over 1 MiB and a held key is released
- **THEN** the up event is queued and no `Error::QueueFull` is returned for it

### Requirement: Double tap releases and the outbox limit
The two up events of a Companion `double_tap` SHALL NOT skip the outbox limit, because they are
sent as `button` events; only the up event of its guard skips it. The up events of an MRP
`double_tap` SHALL skip the limit, because it uses `press`.

#### Scenario: Companion double tap fails
- **WHEN** a Companion `double_tap` fails after its first down event was sent
- **THEN** its guard queues one up event, also when the outbox is over 1 MiB

### Requirement: Low-level releases keep the outbox limit
Releases sent with `companion::Client::button` (`Up`), `mrp::Client::button` (`false`) or
`companion::Client::touch` (`Release`) SHALL NOT skip the outbox limit. The up event of
`key(key, false)` SHALL NOT skip the limit.

#### Scenario: Low-level button release with a full outbox
- **WHEN** the outbox is over 1 MiB and the caller calls `companion::Client::button` with `Up`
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
`swipe` and `tap` SHALL send Companion touch events. The device does not answer touch events, so
`Ok` SHALL mean only that the events were queued. Which protocol a call needs is in
`apple-tv-handle`.

#### Scenario: Tap is queued
- **WHEN** Companion is open and the caller calls `tap(0.5, 0.5)`
- **THEN** the call returns `Ok` once the touch events are queued, without waiting for an answer

### Requirement: Touch coordinates are limited
Touch coordinates SHALL range from 0.0 to 1.0. Each coordinate SHALL be limited to this range, NaN
SHALL be sent as 0.0, and the value SHALL be sent as a whole number on a touch area
of 1000 by 1000. `companion::Client::touch` SHALL send one touch event with the given phase, and
`Ok` SHALL mean only that the event was queued.

#### Scenario: Out of range
- **WHEN** the caller taps at (1.5, NaN)
- **THEN** the touch events have x 1000 and y 0

### Requirement: Swipe moves in steps and ends at the target
`swipe(from, to, duration)` SHALL send a press at `from`, then one move every 16 ms, then a release
at `to` 16 ms after the last move. The number of moves SHALL be `duration` divided by 16 ms,
rounded down, at least one. The moves SHALL lie on the line from `from` to `to`, and the last move
SHALL be at `to`, so the finger is still when it is lifted.

#### Scenario: Swipe of 48 ms
- **WHEN** the caller swipes from (0.0, 0.0) to (1.0, 0.0) in 48 ms
- **THEN** the device gets a press, three moves of which the last is at x 1000, and a release at x 1000, each 16 ms after the one before

### Requirement: A touch is always lifted
When a swipe or tap fails after the press was queued, or its future is dropped, a release SHALL be
queued at the last point that was sent. The release SHALL skip the outbox limit. When the press was
not sent, no release SHALL be sent.

#### Scenario: Swipe canceled
- **WHEN** the future of a swipe is dropped after two moves
- **THEN** a release at the point of the second move is queued

### Requirement: A tap is held for 100 ms
`tap(x, y)` SHALL send a press at the point, wait 100 ms and send a release at the same point. It
SHALL NOT send a click.

#### Scenario: Tap
- **WHEN** the caller taps at (0.5, 0.5)
- **THEN** the device gets a press at (500, 500) and 100 ms later a release at (500, 500)

### Requirement: Every Screensaver key event over Companion is only queued
`key` and `double_tap` of `AppleTv` with `Key::Screensaver` over Companion, and `button` and
`double_tap` of `companion::Client` with `HidCommand::Screensaver`, SHALL only queue the events
and SHALL NOT wait for an answer. `Ok` SHALL mean only that the events were queued. These calls
SHALL NOT fail with `Error::NoAnswer` and SHALL NOT count toward `max_silent_timeouts`.

#### Scenario: Key down and up on an idle device
- **WHEN** `max_silent_timeouts` is 2, the device sends nothing, and the caller sends a down and an up event of `Key::Screensaver` with `key`
- **THEN** both calls return `Ok` without waiting for the request timeout, and the connection stays open

#### Scenario: Double tap of the Screensaver button
- **WHEN** the caller calls `companion::Client::double_tap` with `HidCommand::Screensaver`
- **THEN** the call returns `Ok` once the 4 events are queued, and the device gets down, up, down, up in this order

### Requirement: A double tap sends no release without a press
When the first down event of a Companion `double_tap` fails with an error where
`Error::is_not_sent` is true, the guard SHALL NOT queue an up event.

#### Scenario: Outbox full before the double tap
- **WHEN** the outbox is over 1 MiB and the caller calls a Companion `double_tap`
- **THEN** the call fails with `Error::QueueFull` and the device gets no event of the key

### Requirement: Touch phases have fixed wire values
A Companion touch event SHALL carry its phase in `_tPh`: 1 for `TouchPhase::Press`, 3 for
`TouchPhase::Hold`, 4 for `TouchPhase::Release` and 5 for `TouchPhase::Click`. `swipe` and `tap`
SHALL send a press as `Press`, a move as `Hold` and a release as `Release`.

#### Scenario: A release
- **WHEN** the caller calls `companion::Client::touch` with `TouchPhase::Release`
- **THEN** the touch event has `_tPh` 4
