# Spec Delta

## MODIFIED Requirements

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

## REMOVED Requirements

### Requirement: A tap is held for 100 ms
**Reason**: The iPhone remote sends no touch event for a tap. It sends the Select key down and up.
**Migration**: Call `tap()` without coordinates; see "A tap presses Select". A caller that needs a touch at a point sends `companion::Client::touch` with `TouchPhase::Began` and then `TouchPhase::Ended`.

## ADDED Requirements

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
