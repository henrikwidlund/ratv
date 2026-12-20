# Proposal

## Why

`turn_on` waits until 6 s after the start of a sleep, because tvOS 27 ignores an earlier wake.
Only `turn_off`, `turn_on` and power events set or clear this start. A caller who uses
`press(Key::Sleep)` or `press(Key::Wake)` over Companion gets the wrong result:

- `turn_on` right after `press(Key::Sleep)` sends the wake at once. The device ignores it and
  stays asleep, until the asleep event arrives and sets the start.
- `press(Key::Wake)` leaves the old start. A `turn_off` after it keeps that start, so the next
  `turn_on` does not wait and the device ignores the wake.

## What Changes

- A Companion `press` of `HidCommand::Sleep` that works stores the sleep start when none is
  known, as `turn_off` does. `AppleTv::press(Key::Sleep)` over Companion uses it.
- A Companion `press` of `HidCommand::Wake` that works clears the start, but only when it was
  sent 6 s or more after the start. An earlier wake can be ignored by the device, so the start
  stays and `turn_on` still waits for it.
- `turn_off` and `turn_on` use the same rule through `press`. `press(Key::Wake)` does not wait.
- `hold`, `double_tap`, `button_down`, `button`, `AppleTv::key_down` and `AppleTv::key` do not
  change the start.

Not a breaking change: no signature changes.

Protocol messages: none new. The `_hidC` messages stay the same; only the time of the wake of
`turn_on` changes. Measured on tvOS 27 (a wake 4 s after the sleep fails, 5 s works).

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `device-services`: the sleep start also follows Companion `Sleep` and `Wake` key presses.

## Impact

- Code: `crates/ratv/src/companion/client.rs` (`Shared`, `press`, `turn_on`, `turn_off`),
  rustdoc of `AppleTv::press` in `crates/ratv/src/apple_tv.rs`.
- Tests: `crates/ratv/tests/companion.rs` and a unit test in `client.rs`.
- Docs: `CHANGELOG.md`.
