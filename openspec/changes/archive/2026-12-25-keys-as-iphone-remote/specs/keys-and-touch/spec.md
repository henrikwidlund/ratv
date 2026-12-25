# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
