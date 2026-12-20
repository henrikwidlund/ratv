# Design

## Context

Current State Analysis at commit `a56337f`:

- `companion::Client::button` (`crates/ratv/src/companion/client.rs:855`) sends every button
  state with `request`, so it waits for an answer up to `ClientOptions::timeout`.
- `button_down` (`client.rs:873`) and `ButtonHold::release` (`client.rs:1384`) already send
  `HidCommand::Screensaver` with `send_event` / `queue_event`, because the device does not answer
  it. The fake device in `crates/ratv/tests/support/companion_device.rs` does not answer it
  either.
- `companion::Client::double_tap` (`client.rs:902`) runs four `button` calls with `try_join!`.
- `AppleTv::key` (`crates/ratv/src/apple_tv.rs:870`) and `AppleTv::double_tap` (`apple_tv.rs:818`)
  call `button` and `double_tap` of the Companion client when the key routes to Companion.
- A request that gets no answer fails with `Error::NoAnswer` and counts toward
  `max_silent_timeouts` (`timed_out`, `client.rs:662`). The default limit is 2, so two
  Screensaver events from `key` on an idle device close the connection.

## Goals / Non-Goals

**Goals:**
- `button` and `double_tap` with `HidCommand::Screensaver` only queue, as `button_down` does.

**Non-Goals:**
- The `double_tap` guard that can send an up event when no down event was sent (not part of this change).
- Any change to which requests count as silent.

## Decisions

- In `button`, send `HidCommand::Screensaver` with `send_event`, as `button_down` does. All
  other commands keep `request`. `double_tap` calls `button`, so it needs no own branch, and
  `try_join!` still queues the four events in order.
- `button_down` calls `button` for its down event, so the rule for the down event is in one
  place. `ButtonHold::release` keeps its own `queue_event` call, because its up event skips the
  outbox size limit.
- An up event from `button` does not skip the outbox size limit, as for every other command of
  `button` (the rustdoc of `AppleTv::key` says so).
- Alternative: a check of the command inside `send_request` for every request. Rejected: it hides
  the rule in a general path that also carries messages of callers.

Public API: no signature changes. Not a breaking change. Only the rustdoc of `button`,
`double_tap`, `AppleTv::key` and `AppleTv::double_tap` changes.

```rust
// companion::Client, unchanged signature:
pub async fn button(&self, command: HidCommand, state: ButtonState) -> Result<(), Error>;
```

```rust
// Returns once both events are queued; no NoAnswer, no silent timeout.
tv.key(Key::Screensaver, true).await?;
tv.key(Key::Screensaver, false).await?;
```

Bounds: none new. The calls fail with `Error::QueueFull` when the outbox is full, as `send_event`
does.

## Risks / Trade-offs

- [A tvOS version answers the Screensaver button] → An answer with no waiting request is
  dropped and logged at debug level (`response without request`).
- [The caller loses the signal that the device got the event] → The device never answers this
  button, so no signal existed. `Ok` means queued, and the rustdoc says so.

## Migration Plan

Verification: tests against the fake devices in `crates/ratv/tests/companion.rs` and
`crates/ratv/tests/both.rs`, built
with the default features, and a test with a real Apple TV: `key(Key::Screensaver, true)` and
`key(Key::Screensaver, false)` return at once, the screensaver starts, and the connection stays
open.
