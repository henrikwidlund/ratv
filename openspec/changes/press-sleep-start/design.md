# Design

## Context

Current State Analysis at commit `d6ab4a7`:

- `Shared::asleep_at` (`crates/ratv/src/companion/client.rs:169`) holds the sleep start.
  `power_event` (`client.rs:287`) sets it on `Asleep` with `get_or_insert_with` and clears it on
  `Awake`, `Screensaver` and `Idle`. `wake_wait` (`client.rs:304`) returns the time left until
  `WAKE_AFTER_SLEEP` (6 s, `client.rs:54`).
- `turn_on` (`client.rs:1300`) sleeps for `wake_wait`, presses `HidCommand::Wake` and then clears
  the start. `turn_off` (`client.rs:1321`) presses `HidCommand::Sleep` and then sets the start
  with `get_or_insert_with`.
- `press` (`client.rs:882`) clicks a button (`button_down` and `release`) and does not touch the
  start. `hold` (`client.rs:952`), `double_tap` (`client.rs:917`), `button_down`
  (`client.rs:894`) and `button` (`client.rs:871`) do not either.
- `AppleTv::press` (`crates/ratv/src/apple_tv.rs:807`) routes over `key_route`
  (`apple_tv.rs:703`), Companion first, and calls `companion::Client::press` with
  `HidCommand::Sleep` or `HidCommand::Wake` (`apple_tv.rs:183`). `AppleTv::hold`
  (`apple_tv.rs:845`), `double_tap` (`apple_tv.rs:819`), `key_down` (`apple_tv.rs:860`) and
  `key` (`apple_tv.rs:872`) use the matching Companion calls.

So `turn_on` after `press(Key::Sleep)` does not wait, and `press(Key::Wake)` leaves a start that
a later `turn_off` keeps.

## Goals / Non-Goals

**Goals:**
- A Companion click of `Sleep` or `Wake` updates the sleep start as `turn_off` and `turn_on` do.

**Non-Goals:**
- A wait in `press(Key::Wake)`. `press` sends the key at once; `turn_on` is the call that waits.
- The start for `hold`, `double_tap`, `button_down`, `button`, `key_down` and `key`. No capture
  shows when the device sleeps for a held or double `Sleep` key, and these are low-level calls.
  An asleep event from the device still sets the start.
- MRP: an MRP client has no sleep start, and `turn_on` needs Companion.

## Decisions

- **The rule lives in `companion::Client::press`.** A new `Shared::clicked(command, sent)` runs
  after a click works. `Sleep` sets the start with `get_or_insert_with`. `Wake` clears it when
  `sent` is 6 s or more after the start. `turn_off` and `turn_on` call `press` and get the same
  rule, so there is one code path. Alternative: route `Key::Sleep` and `Key::Wake` in
  `AppleTv::press` to `turn_off` and `turn_on`. Rejected: `press(Key::Wake)` would wait up to 6 s,
  and `companion::Client::press` would still not follow the rule.
- **A `Wake` before the 6 s keeps the start.** The device can ignore it and stay asleep. If it
  clears the start, a later `turn_on` sends the wake at once and the device ignores it too. If the
  device did wake, its awake event clears the start.
- **`sent` is the time before the press.** That is when the key goes to the device. For
  `turn_on`, it is after the wait, so its click always clears the start that it waited for. A
  start that an asleep event sets during the click of `turn_on` is later than `sent` and stays;
  the device fell asleep after the wake was sent.
- `clicked` returns before it takes the lock for any other button. Other keys only read the
  clock once in `press`.

Public API: no new items, no signature changes. Only rustdoc changes on
`companion::Client::press`, `companion::Client::turn_on` and `AppleTv::press`.

Bounds: none new.

## Risks / Trade-offs

- [A `Sleep` click that the device ignores] → `turn_on` waits up to 6 s more. A wake that is too
  early costs more: the device stays asleep.
- [The device wakes from an early `press(Key::Wake)`] → The start stays until the awake event,
  about 5 s later. A `turn_on` in that time waits the rest of the 6 s.

## Migration Plan

Verification: unit test `clicks_set_and_clear_sleep_start` in
`crates/ratv/src/companion/client.rs`; tests `turn_on_waits_after_sleep_key`,
`wake_key_clears_sleep_start` and `early_wake_key_keeps_sleep_start` in
`crates/ratv/tests/companion.rs` (fake Companion device, paused time). The first two fail without
the change. The existing `turn_on` and `turn_off` tests still pass. No parser changes, so no fuzz
target change.

Test with a real Apple TV: `press(Key::Sleep)` and right after it `turn_on`; the device wakes.

## Open Questions

None.
