# Design

## Context

See proposal.md for the reason. This file compares the touch input of ratv with the touch input
of the iPhone remote, and says how each difference is removed.

### Sources and evidence

The iPhone side comes from a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteUI,
TVRemoteCore, Rapport). The device side comes from a code read of tvOS 27.3.1 (AppleTV18,1,
build 24K330: rapportd). No capture of an iPhone exists.

Each row of the table below has an evidence level:

- `code`: read in the iOS code.
- `assumed`: not read. The row says what is assumed.

Two facts hold for the table:

- Release iOS uses the legacy names (`_hidC`, `_hidT`, `_touchStart`) only while the feature flag
  `TVRemoteCore/InputEvents` is off. The flag is not in the feature flag file of iOS 27.3.1, so
  it is assumed to be off. ratv keeps the legacy names.
- The order of the keys inside a message cannot be proven from code. It needs a capture of an
  iPhone.

### Current State Analysis

Measured against commit `3be1bcb`. Short names: `message.rs` is
`crates/ratv-companion/src/message.rs`, `client.rs` is `crates/ratv/src/companion/client.rs`,
`apple_tv.rs` is `crates/ratv/src/apple_tv.rs`, `touch.rs` is `crates/ratv/src/touch.rs`,
`companion_device.rs` is `crates/ratv/tests/support/companion_device.rs`, `companion.rs` is
`crates/ratv/tests/companion.rs`.

Counts today:

- `TouchPhase` has 4 phases: `Press` 1, `Hold` 3, `Release` 4, `Click` 5 (`message.rs:788`).
- `companion::Client` has 3 touch calls: `touch` (`client.rs:1500`), `swipe` (`client.rs:1523`)
  and `tap` (`client.rs:1560`). `AppleTv` has 2: `swipe` (`apple_tv.rs:1772`) and `tap`
  (`apple_tv.rs:1785`). Both need Companion (`apple_tv.rs:710`).
- One function builds every touch event (`client.rs:1504`). One guard lifts the finger
  (`client.rs:1773`, `client.rs:1799`).
- `touch.rs` has 2 constants (`STEP` 16 ms at `touch.rs:8`, `TAP_HOLD` 100 ms at `touch.rs:11`)
  and one swipe function (`touch.rs:39`).
- The fake device records 3 values of each `_hidT` event: x, y and the phase
  (`companion_device.rs:50`, `companion_device.rs:633`). It does not record `_ns`.
- No allocation test measures a touch event.

| # | iPhone | ratv at `3be1bcb` | Evidence | This change |
|---|--------|-------------------|----------|-------------|
| 1 | `_tPh`: 1 Began, 2 Moved, 3 Stationary, 4 Ended, 5 Cancelled. The iPhone never sends 3. tvOS reads 1 to 3 as "finger down" | `Press` 1, `Hold` 3, `Release` 4, `Click` 5 (`message.rs:788`); a swipe sends its moves as 3 (`client.rs:1538`) | code | Apple's five names; moves are sent as 2 (D1) |
| 2 | A tap sends no `_hidT`. It sends `_hidC` 6 with `_hBtS` 1 and then `_hBtS` 2, with no wait between them | `_hidT` press, 100 ms, release (`client.rs:1560`, `touch.rs:11`) | code | Select down and up (D2) |
| 3 | A swipe: nothing at finger down. At the first move: Began at a start point that depends on the direction: right (0.2, 0.5), left (0.8, 0.5), down (0.5, 0.2), up (0.5, 0.8). Then Moved events, then Ended. When the finger leaves the virtual area: Ended, and a new Began at the start point | Press at `from`, a move every 16 ms on a line, release at `to` (`touch.rs:39`, `client.rs:1523`) | code | new `swipe_direction` (D3); `swipe` stays as a kept difference (D4) |
| 4 | `_ns` is the time since the boot of the phone, in ns | ns since the connect (`client.rs:515`, `client.rs:1510`) | code | one clock of the process (D5) |
| 5 | `_cx`, `_cy`: position times 1000, cut toward zero | rounded (`client.rs:1508`) | code | cut (D6) |
| 6 | The rate of the Moved events is the rate of the touch callbacks of the phone. The number is not in the code | one move every 16 ms (`touch.rs:8`) | assumed | no change: 16 ms |

No difference: the content of `_touchStart` (1000 by 1000, flags 0), the five keys of `_hidT`
and their types, the finger index 1, and that `_hidT` is an event without an answer.

tvOS uses `_ns` only relative to the Began event of the stroke, and reads the phases 1, 2 and 3
in the same way (code read of rapportd). So rows 1 and 4 have no known effect on the device.
They are removed because the maintainer's rule is to send what the iPhone sends (ADR 0045).

### Order

This is change 3 of the changes that make the Companion connection follow the iPhone remote.
Each change is implemented, tested on a device and archived before the next one starts:

1. `companion-session-as-iphone-remote`
2. `keys-as-iphone-remote`
3. `touch-as-iphone-remote` (this change)

What this change needs from the earlier ones:

- Change 2 makes a Companion `press` send the key up without a wait for the answer to the key
  down. `tap` calls `press`, so only with change 2 a tap is the Select down and up "with no wait
  between them" of row 2. This change adds no key code of its own for that.
- Change 1 sends `_touchStart` after the answer to `TVRCSessionStart`, keeps the `_i` of the
  `_touchStart` answer, and sends `_touchStop` with that `_i` at close. This change does not
  touch any of the three. A touch event needs no id: it is sent also when the device did not
  answer `_touchStart`, as at `3be1bcb`.

Requirements of the living specs that this change modifies and that an earlier change of the
list may also modify. Task 1.1 puts each delta on the living text again before the code work
starts:

| Requirement | Capability | Earlier change that modifies it |
|-------------|------------|-----------------------------------|
| Some calls use Companion only | `apple-tv-handle` | none as planned; change 2 only if it adds a Companion-only call. This change adds only `swipe_direction` |
| Releases skip the outbox limit | `keys-and-touch` | none as planned; change 2 only if it names the up event of the new `press`. This change adds `tap` to the key calls and the strokes of `swipe_direction` |
| Low-level releases keep the outbox limit | `keys-and-touch` | none as planned. This change only writes the new phase names |

Only this change modifies "Touch events are not answered", "Touch coordinates are limited", "A
touch is always lifted" and "Touch phases have fixed wire values", and removes "A tap is held
for 100 ms".

## Goals / Non-Goals

**Goals:**

- Over Companion, a tap, a swipe by direction and each touch event have the form of the table.
- The touch phases have Apple's names.
- A touch event allocates no more than today, and a test measures it.
- Every finger that was put down is lifted, also when a call fails or its future is dropped
  (ADR 0033).

**Non-Goals:**

- The start, the id and the stop of the touch session (`_touchStart`, its `_i`, `_touchStop`):
  change 1.
- `click` and the timing of `press`: change 2.
- The removal of `swipe(from, to, duration)`. The maintainer keeps it (D4).
- The names of the feature flag path (`HIDTouchStart` and others).
- A lock that keeps two touch calls apart. Two swipes at the same time mix their events on the
  one finger of the session, as at `3be1bcb`. The rustdoc says so.
- More than one finger.

## Decisions

The maintainer decided on 2026-12-24 to follow the iPhone remote for touch, and decided the
names and the forms below.

### D1. The touch phases get Apple's names

`TouchPhase` is `Began` 1, `Moved` 2, `Stationary` 3, `Ended` 4, `Canceled` 5. The old names
`Press`, `Hold`, `Release` and `Click` are removed, with no second name for them. `Canceled` is
spelled in American English; Apple writes `Cancelled`.

- `swipe` and `swipe_direction` send `Began`, then `Moved` for each move, then `Ended`. They
  never send `Stationary` or `Canceled`.
- `companion::Client::touch` sends any of the five. `Stationary` and `Canceled` exist for
  callers that build their own strokes. The library adds no rule for them: `touch` sends one
  event and tracks no state, as at `3be1bcb` (`client.rs:1500`).
- A release that a caller sends with `touch` (`Ended` or `Canceled`) does not skip the outbox
  limit, as `Release` at `3be1bcb`.

Alternative: keep `Press`, `Hold` and `Release`, add `Move`, and rename only `Click`. Not chosen:
the maintainer wants Apple's names for all five. The library is alpha, so the break is accepted.

### D2. `tap` presses Select

`tap()` takes no coordinates. `companion::Client::tap` is `press(HidCommand::Select)`, and
`AppleTv::tap` calls it. It sends no `_hidT` event. `touch::TAP_HOLD` is removed.

- Result: the result of that `press`. `Ok` means that the device answered both key events. At
  `3be1bcb`, `Ok` of `tap` meant only that two touch events were queued.
- Call without Companion: `AppleTv::tap` fails with `Error::NotConnected(Protocol::Companion)`
  and sends nothing, as at `3be1bcb` (`apple_tv.rs:1787`). It does not fall back to MRP: a
  caller that wants the fallback calls `press(Key::Select)`.
- Call after close, full outbox, no answer of the device, two calls at once, a dropped future:
  all as `press` of Select (`client.rs:1167`). No rule of its own.
- `AppleTv::tap` still ends the paused-skip state first, as every key and touch call
  (`apple_tv.rs:1786`).

Alternatives. (a) One `_hidC` message with `_hBtS` 0 through `click` of change 2. Not chosen:
the iPhone sends that form only for some buttons of its player panel; for a tap of the touch
area it sends down (1) and up (2). (b) Keep `tap(x, y)` and ignore the coordinates. Not chosen:
arguments without an effect are easy to misread. (c) Remove `tap`, because
`press` of Select does the same. Not chosen: the maintainer decided that `tap` stays.

### D3. New `swipe_direction`

`swipe_direction(direction, distance, duration)` sends a swipe in the form of the iPhone. All
positions are computed in whole units of the touch area of 1000 by 1000, so the points
of a stroke are exact:

- `distance` is in units of the touch area: 1.0 is its full width or height. It is limited to
  0.0 to 8.0, and NaN counts as 0.0, as for touch coordinates. `total` is the limited distance
  times 1000, cut toward zero. A `total` of 0 sends nothing and returns `Ok` before anything
  is queued, also on a closed connection. This zero rule is the rule of
  `companion::Client::swipe_direction`. `AppleTv::swipe_direction` first ends the paused-skip
  state and needs Companion, as `swipe` (`apple_tv.rs:1778`), so a handle with only MRP gets
  `Error::NotConnected(Protocol::Companion)` for every distance, also 0.0.
- A stroke starts with `Began` at the start point of its direction (row 3), which is 800 units
  from the edge. Each stroke covers 800 units, and the last one covers the rest (1 to 800
  units). So the number of strokes is `total` divided by 800, rounded up. A `total` of 800 is
  one stroke, 1600 is two, and 8000 is ten. No stroke is empty.
- The moves are counted over the whole distance: `duration` divided by 16 ms, rounded down, and
  at least the number of strokes. So each stroke has at least one move. A duration with more
  16 ms steps than fit in 32 bits counts as that maximum, as for `swipe` (`touch.rs:23`).
- The moves are spread over the strokes by distance. With `n` moves in all, the library has
  sent `n` times `e` divided by `total` moves, rounded down, at the end of a stroke; `e` is the
  distance covered up to the end of that stroke. The product is computed in 64 bits.
- Move `j` of the `m` moves of a stroke is `len` times `j` divided by `m` units from the start
  point, rounded down; `len` is the length of the stroke. So the last move of a stroke is at
  the edge, or at the end point for the last stroke.
- Timing: the first move of a stroke is sent 16 ms after its `Began`, and each later move 16 ms
  after the move before it. `Ended` is sent at the point of the last move, with no wait after
  that move. When more distance is left, the `Began` of the next stroke follows the `Ended`
  with no wait.
- This differs from `swipe`, which rests 16 ms between its last move and its release, so that
  the finger is still when it lifts (`touch.rs:54`). Reason: the iPhone sends Ended when the
  finger lifts and adds no wait of its own, and at a restart it sends Ended and the next Began
  in one step (row 3). `swipe_direction` follows the iPhone; `swipe` keeps its rest.
- The call takes the number of moves times 16 ms. That is longer than `duration` only when
  `duration` has fewer 16 ms steps than the swipe has strokes.
- Examples, with the x value of each point: distance 0.6 in 48 ms to the left is one stroke
  with moves at 600, 400 and 200, and takes 48 ms. Distance 1.2 in 96 ms to the right is 6
  moves: four in the first stroke (400, 600, 800, 1000) and two in the second (400, 600); it
  takes 96 ms. Distance 8.0 in 16 ms is 10 strokes with one move each, and takes 160 ms.

Edge cases, each decided as `swipe` does it at `3be1bcb`:

- Call without Companion: `AppleTv::swipe_direction` fails with
  `Error::NotConnected(Protocol::Companion)` (`apple_tv.rs:710`), for every distance.
- Call after close: the first `Began` fails with `Error::Closed` (`client.rs:1034`); nothing is
  sent.
- Full outbox: `Began` and `Moved` do not skip the limit and fail with `Error::QueueFull`
  (`client.rs:274`). `Ended` skips it. When a `Began` fails, the call returns the error and
  sends no release for that stroke; the strokes before it were already released. When a
  `Moved` fails, the release of the open stroke is queued at the last point that was sent, and
  the call returns the error.
- Dropped future: the guard queues one `Ended` at the last point of the open stroke. A future
  cannot be dropped between an `Ended` and the next `Began`, because there is no wait between
  them.
- The device does not answer: touch events have no answer, so `Ok` means only that the events
  were queued.
- Two calls at once: not kept apart (Non-Goals).

Code shape: the stroke rule is a function in `touch.rs` next to `swipe`, so it is tested with a
paused clock and without a connection. The state "a stroke is open" and the guard that lifts
the finger are in `touch.rs` too, and `swipe` uses the same guard; the guard of `client.rs`
(`client.rs:1773`) is removed. The functions of `touch.rs` take two callbacks from `client.rs`:
`send` queues one event and takes its phase as a `TouchPhase` (the `Phase` enum of `touch.rs`
is removed), and `lift` queues an `Ended` that skips the outbox limit. The guard
holds the last point of the open stroke. A `Began` or `Moved` that was queued sets the point,
an `Ended` that was queued clears it, and a `Began` that fails leaves it empty. When the
function returns an error or its future is dropped while a point is held, the guard calls
`lift` one time at that point. So the unit tests of `touch.rs` cover each lift rule, also "a
failed press of a later stroke sends no second release", and no test needs an outbox that is
filled to an exact size. Both callbacks take a point in whole units; `swipe` converts its
`f64` points with the rule of D6 first.

Alternative for the distance limit: no limit. Not chosen: a caller mistake such as a distance
in pixels would send touch events for a very long time. 8.0 is ten strokes.

### D4. `swipe(from, to, duration)` stays

`swipe` keeps its signature, its points and its timing. Only the phase of its moves changes
(`Moved`, D1) and the cut of its coordinates (D6). This is a kept difference (ADR 0045): the
iPhone has no swipe between two free points, and it always starts at the fixed point of the
direction. The maintainer decided on 2026-12-24 that it stays, so a caller can still make any
stroke.

### D5. `_ns` uses one clock of the process

`_ns` is the time since the library first used its touch clock in the process. The clock is one
`std::sync::OnceLock<std::time::Instant>` in `touch.rs`. The connect of the first Companion
client starts it, so the first touch event does not have `_ns` 0. `touch_base` of the
connection (`client.rs:97`) is removed.

- The clock is monotonic, so `_ns` never goes back, and it does not start again with a new
  connection. Two events can have the same `_ns` on a platform with a coarse clock.
- A value above 64 bits is sent as the largest value, as at `3be1bcb` (`client.rs:1510`). That
  takes more than 500 years.
- Named difference (ADR 0045): the iPhone sends the time since its boot. The standard library
  has no call for the boot time without `unsafe` code (ADR 0027) or a new dependency. tvOS
  reads `_ns` only relative to the start of a stroke.

Alternatives: a new dependency for the boot time; or keep the time since the connect. Not
chosen: the maintainer decided on the process clock.

### D6. Coordinates are cut toward zero

`_cx` and `_cy` are the limited value (0.0 to 1.0, NaN as 0.0) times 1000, cut toward zero. At
`3be1bcb` they are rounded (`client.rs:1508`). So 0.9999 is sent as 999, not 1000. Each value
of the form `k / 1000` with a whole `k` from 0 to 1000 is still sent as `k` (checked for all
1001 values).

## Public API

`ratv`:

```rust
// `ratv::companion::TouchPhase` (the type of `ratv-companion`). BREAKING: all names change.
pub enum TouchPhase { Began = 1, Moved = 2, Stationary = 3, Ended = 4, Canceled = 5 }

/// Direction of `swipe_direction`.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwipeDirection { Up, Down, Left, Right }

impl AppleTv {
    pub async fn tap(&self) -> Result<(), Error>;                             // BREAKING
    pub async fn swipe_direction(
        &self,
        direction: SwipeDirection,
        distance: f64,
        duration: Duration,
    ) -> Result<(), Error>;                                                   // new
    pub async fn swipe(
        &self,
        from: (f64, f64),
        to: (f64, f64),
        duration: Duration,
    ) -> Result<(), Error>;                                                   // same signature
}

// `companion::Client` has the same three calls with the same signatures, and:
impl companion::Client {
    pub async fn touch(&self, x: f64, y: f64, phase: TouchPhase) -> Result<(), Error>; // same
}
```

```rust
tv.tap().await?;                                   // Select down and up
tv.swipe_direction(SwipeDirection::Left, 0.6, Duration::from_millis(200)).await?;

// A touch at a free point, for a caller that used `tap(x, y)`:
let client = tv.companion().ok_or("no Companion")?;
client.touch(0.5, 0.5, TouchPhase::Began).await?;
client.touch(0.5, 0.5, TouchPhase::Ended).await?;
```

`SwipeDirection` is in `ratv::companion` and is re-exported at the root of `ratv`, both behind
the `companion` feature. `TouchPhase` is re-exported in `ratv::companion` as today.

Breaking: `tap(x, y)` does not compile; every use of `TouchPhase::Press`, `Hold`, `Release` or
`Click` does not compile. Not breaking, with a behavior change: `swipe` (moves with phase 2,
coordinates cut), `touch` (coordinates cut, `_ns` from the process clock).

`ratv-companion` (`ratv_companion::message`):

```rust
pub enum TouchPhase { Began = 1, Moved = 2, Stationary = 3, Ended = 4, Canceled = 5 } // BREAKING
```

`Touch` keeps its fields. The doc of `Touch::timestamp_ns` no longer says "since the touch
session started": the field is the `_ns` value, and the caller chooses the clock.

All values are typed (ADR 0040): the direction is an enum, and it is non-exhaustive as the
other public enums of `ratv`. `TouchPhase` mirrors the wire and is not.

## Bounds

- `swipe_direction`: the distance is at most 8.0, so at most 10 strokes. The number of moves
  follows the duration, as for `swipe` today, and is at least the number of strokes. The call
  takes the number of moves times 16 ms: the release and the next press add no wait.
- `tap`: the bounds of `press` (one request timeout for the answers).
- The touch clock: one value for the process, set one time, never freed.
- No new queue and no new buffer. Touch events use the outbox with its limit of 1 MiB; only the
  `Ended` of `swipe` and of each stroke of `swipe_direction` skips it, at most one per stroke.

## Hot paths

A touch event (`touch`, `swipe`, `swipe_direction`) is encoded into the outbox, as today. The
process clock and the cut of the coordinates add no allocation. New allocation test: after the
first event, a `touch` call allocates nothing. Each measured call sends another x value and
asserts that the device got an event with that x and with an `_ns` that is not smaller than the
one before (ADR 0037).

## Risks / Trade-offs

Failure Mode Analysis (the public API, hot paths, task lifecycle of a dropped call):

- [`tap()` does not select in an app that reads touch] → It is what the iPhone sends for a tap.
  `touch` still sends raw touch events. Device test of `tap`.
- [A caller of `tap(x, y)` loses the touch at a point] → The compile error points at the call.
  `CHANGELOG.md` and the rustdoc of `tap` show the two `touch` calls that replace it.
- [`Ok` of `tap` now needs an answer of the device, so `tap` can fail with a timeout where it
  returned `Ok` before] → `CHANGELOG.md` names it. It is the result of every key press.
- [A stroke of `swipe_direction` that restarts moves the focus one step too many] → Device test
  with distances 0.6, 0.8 and 1.6. A distance that ends at a stroke edge sends no empty stroke
  (D3).
- [A release with no rest before it is read by tvOS as a fast flick, so `swipe_direction` moves
  the focus further than `swipe` over the same distance] → It is what the iPhone sends. The
  device test logs the steps of the focus for each distance, and the rustdoc names the
  difference to `swipe`.
- [A finger stays down after a failed or dropped `swipe_direction`] → One guard for the open
  stroke; tests for a drop in the second stroke, for a failed move and for a failed press
  (tasks.md 4.3).
- [Phase 2 for the moves of `swipe` changes what the device does] → tvOS reads the phases 1 to
  3 in the same way (code read). The device test runs `swipe` with the strokes of today.
- [A cut coordinate is one unit lower than the rounded one] → One unit is 0.1 % of the touch
  area. Whole units are exact (D6).
- [`_ns` from another clock breaks the stroke timing of tvOS] → tvOS reads `_ns` relative to
  the Began event of the stroke, and all events of a stroke use the same clock. Device test.
- [The allocation test is flaky on a coarse clock] → It asserts the x value of each event, and
  only that `_ns` is not smaller.
- [Callers of the old phase names] → Compile errors, one per use. `CHANGELOG.md` lists the old
  and the new name of each phase.

Trade-off: the source is a code read of one iOS version. The device test is the check, and a
part that fails there is not shipped (ADR 0019).

## Migration Plan

Verification target: unit tests in `ratv-companion` (`message.rs`) and in `ratv` (`touch.rs`,
with a paused clock); tests against the fake Companion device in `crates/ratv/tests`; the new
allocation test; a test with a real Apple TV. No parser changes, so no fuzz target changes.
Built with the feature sets of the project context; the code needs `companion`.

Device test (tvOS 27.3 or later; the maintainer starts the run of the guided script, which
sends each command itself and logs it with its time):

| Check | Expected |
|-------|----------|
| `tap` on the Home Screen with an app in focus | the app opens |
| `swipe_direction` in the four directions with distances 0.6, 0.8 and 1.6 on the Home Screen | the focus moves in that direction; the script asks for the number of steps of each run |
| `swipe` with the four strokes of the `remote` example | the focus moves as before this change |
| `touch` with `Began`, `Moved` and `Ended` in a row, sent with `companion::Client::touch`, the call of the `touch=<x>,<y>,<phase>` command of the `remote` example | the focus moves, no finger stays down |

The pull request names the Apple TV model and the tvOS version of the run.

Result of the device test (2026-12-25, AppleTV18,1, tvOS 27.3, HDMI-CEC off; guided probe
`crates/ratv/examples/companion_touch_probe.rs`; the steps are counted by eye). No part failed,
so every part is shipped. An older tvOS version was not tested (maintainer choice).

| Check | Result |
|-------|--------|
| `tap` on the Home Screen | the app in focus opened |
| `swipe_direction`, distance 0.6, 200 ms, each direction, then the same distance back | 2 steps in each of the four directions; the focus came back to the start item |
| `swipe_direction`, distance 0.8, 200 ms | 3 steps in each of the four directions; the focus came back to the start item |
| `swipe_direction`, distance 1.6, 200 ms (two strokes) | up and down: about 8 steps; right and left: about 4 steps in one run and too fast to count in the other; the focus came back to the start item in every run |
| `swipe` with the four strokes of the `remote` example (0.3 to 0.7), each followed by the opposite stroke | right and left: 1 step and back; down, then up: 2 steps and back; up, then down: 1 step up and 2 steps down |
| `touch` with `Began`, six `Moved` events and `Ended` from 0.2 to 0.8, then the same back | the focus moved about one step to the right and came back; nothing stayed held |

Notes on the result:

- A swipe of two strokes moved the focus further than two swipes of one stroke (about 8 steps
  for 1.6 up or down, 3 steps for 0.8). The count of a fast swipe is not exact, and a row can
  end before the swipe does. The focus came back to the start item each time, so both
  directions moved the same number of steps.
- The last `swipe` run (up, then down) did not end on the start item. The probe does not show
  whether a row above the start item existed. The other three `swipe` runs came back.

Migration for callers:

| At `3be1bcb` | With this change |
|--------------|------------------|
| `tap(x, y)` | `tap()`; for a touch at a point, `touch` with `Began` and then `Ended` |
| `TouchPhase::Press` | `TouchPhase::Began` |
| `TouchPhase::Hold` | `TouchPhase::Moved` for a move; `TouchPhase::Stationary` keeps the value 3 |
| `TouchPhase::Release` | `TouchPhase::Ended` |
| `TouchPhase::Click` | `TouchPhase::Canceled` (5 never was a click) |

Rollback: revert the commit. No stored data changes.

## Open Questions

None. The maintainer decided the form of `tap`, the names of the phases and of the new call,
and the clock of `_ns` on 2026-12-24.
