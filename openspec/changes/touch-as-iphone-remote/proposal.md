# Proposal

## Why

Over Companion, ratv does not send for touch what the iPhone remote sends. A code read of
iOS 27.3.1 and tvOS 27.3.1 on 2026-12-24 found these differences:

- ratv sends a tap as two touch events. The iPhone sends the Select key down and up.
- ratv names the touch phases in its own way. It has no name for phase 2 (Moved), which the
  iPhone uses for every move, and it calls phase 5 `Click`; Apple's phase 5 is "cancelled".
- ratv has no swipe in the form of the iPhone: a start point that depends on the direction, and
  a long swipe split into strokes.
- The time and the coordinates of a touch event are computed in another way.

The Apple TV is built and tested against the iPhone remote. The maintainer's rule is to match
the iPhone remote as closely as possible
([ADR 0045](../../../docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md)). On
2026-12-24 the maintainer decided to do so for touch.

## What Changes

Companion only. MRP does not change.

- **BREAKING**: `TouchPhase` gets Apple's names for all five phases: `Began` (1), `Moved` (2),
  `Stationary` (3), `Ended` (4) and `Canceled` (5). `Press`, `Hold`, `Release` and `Click` are
  removed. `Moved` is new. `Canceled` is the American English spelling of Apple's `Cancelled`.
- A swipe sends its moves with phase 2 (`Moved`). At commit `3be1bcb` it sends them with
  phase 3.
- **BREAKING**: `tap()` takes no coordinates. It sends the Select key down and up, as `press`
  of Select does, and no `_hidT` event. Its `Ok` means that the device answered, as for a key
  press.
- New `swipe_direction(direction, distance, duration)` with the new enum `SwipeDirection`: a
  swipe in the form of the iPhone, with a fixed start point for each direction, and long
  swipes split into strokes.
- Kept difference: `swipe(from, to, duration)` stays. The iPhone has no swipe between two free
  points. The maintainer decided that this call stays, so a caller can still make any stroke.
- `_ns` of a touch event is the time since the library first used its touch clock in the
  process. It does not start at 0 for each connection. Named difference: the iPhone sends the
  time since its boot, which the Rust standard library cannot read.
- `_cx` and `_cy` are cut toward zero, not rounded.

Not in this change:

- `_touchStart` after the answer to `TVRCSessionStart`, the `_i` of its answer, and
  `_touchStop` at close. They belong to the change `companion-session-as-iphone-remote`.
- `click`, and `press` without a wait between down and up. They belong to the change
  `keys-as-iphone-remote`, which is implemented before this one. `tap` uses its `press`.

Protocol messages: Companion `_hidT` (the keys `_ns`, `_tFg`, `_cx`, `_cy`, `_tPh`) and `_hidC`
(code 6, Select, for `tap`).

Source: a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteUI, TVRemoteCore, Rapport)
and tvOS 27.3.1 (AppleTV18,1, build 24K330: rapportd). No capture of an iPhone exists. The
change must be tested on a real Apple TV with tvOS 27.3 or later.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `keys-and-touch`: the names of the touch phases and the phase of a move; `tap` as a Select
  press; `swipe_direction`, its strokes and its timing; the touch time and the cut of the
  coordinates; which releases skip the outbox limit.
- `apple-tv-handle`: `swipe_direction` is a Companion-only call.

## Impact

- Code: `crates/ratv-companion/src/message.rs` (`TouchPhase`, the doc of `Touch`),
  `crates/ratv/src/touch.rs` (the stroke rule, the touch clock, `SwipeDirection`),
  `crates/ratv/src/companion/client.rs`, `crates/ratv/src/companion/mod.rs` and
  `crates/ratv/src/lib.rs` (re-exports of `SwipeDirection`), `crates/ratv/src/apple_tv.rs`,
  `crates/ratv/src/error.rs` (rustdoc only).
- Tests: `crates/ratv/tests/companion.rs`, `crates/ratv/tests/both.rs`,
  `crates/ratv/tests/support/companion_device.rs` (the fake device also records `_ns`), the
  unit tests in the files above, and one new allocation test.
- Examples: `crates/ratv/examples/remote.rs` (`tap` without coordinates, a command for
  `swipe_direction`, a command for one touch event), `crates/ratv/examples/session_probe.rs`
  (its tap step calls `tap()`), and the new guided probe
  `crates/ratv/examples/companion_touch_probe.rs` with its entry in `crates/ratv/Cargo.toml`.
- The fake device also gets a way to not answer `_touchStart`, if it has none yet.
- Docs: rustdoc, `README.md`, `crates/ratv/README.md`, `docs/ARCHITECTURE.md`, `docs/mrp-virtual-touch.md` (one sentence), `CHANGELOG.md`.
- Callers: code that uses `tap(x, y)`, `TouchPhase::Press`, `TouchPhase::Hold`,
  `TouchPhase::Release` or `TouchPhase::Click` does not compile. design.md has the table of
  the new names.
