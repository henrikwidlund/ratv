# Proposal

## Why

The Apple TV does not answer the Companion `Screensaver` button. `press`, `hold` and `button_down`
already only queue it. But `companion::Client::button` and `double_tap`, and `AppleTv::key` and
`AppleTv::double_tap` over Companion, send it as a request and wait for an answer. So each such
call waits the full request timeout and fails with `Error::NoAnswer`. Each timeout also counts as
a silent timeout: with the default `max_silent_timeouts` of 2, a down and an up of
`Key::Screensaver` on an idle device close a live connection.

## What Changes

- `companion::Client::button` and `companion::Client::double_tap` with `HidCommand::Screensaver`
  only queue the events. `Ok` means that they were queued.
- So `AppleTv::key` and `AppleTv::double_tap` with `Key::Screensaver` over Companion do the same.
- No timeout, no `Error::NoAnswer`, and no silent timeout for these calls.

Not a breaking change: the signatures stay the same; only the wait goes away.

Protocol messages: the Companion `_hidC` request with command 11 (`Screensaver`). The rule that
the device does not answer it comes from the existing spec (keys-and-touch, "Ok means queued
when the device does not answer"). A test with a real Apple TV on tvOS 27.3 checks it again
(tasks.md).

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `keys-and-touch`: a new requirement says that `key` and `double_tap` of `AppleTv` over Companion,
  and `button` and `double_tap` of `companion::Client`, only queue the `Screensaver` events.

## Impact

- Code: `crates/ratv/src/companion/client.rs` (`button`, `button_down`, `double_tap`), rustdoc
  of `AppleTv::key` and `AppleTv::double_tap`.
- Docs: `docs/ARCHITECTURE.md` (the list of messages that skip the outbox size limit).
- Tests: `crates/ratv/tests/companion.rs`, `crates/ratv/tests/both.rs`.
- `CHANGELOG.md`.
