# Tasks

## 1. Code

- [x] 1.1 In `companion::Client::button`, send `HidCommand::Screensaver` with `send_event`; keep `request` for the other commands
- [x] 1.2 Rustdoc: `companion::Client::button` and `double_tap`, `AppleTv::key` and `AppleTv::double_tap` say that for the Screensaver button `Ok` means only queued
- [x] 1.3 `companion::Client::button_down` sends its down event with `button`

## 2. Tests

- [x] 2.1 `crates/ratv/tests/companion.rs`: with `max_silent_timeouts` 2 and a short own limit, `button(Screensaver, Down)` and `button(Screensaver, Up)` return `Ok` before the request timeout, the device gets both events, and the connection stays open; fails without 1.1
- [x] 2.2 `crates/ratv/tests/companion.rs`: `double_tap(Screensaver)` returns `Ok` within a short own limit and the device gets down, up, down, up; fails without 1.1
- [x] 2.3 `crates/ratv/tests/both.rs`: `AppleTv::key(Key::Screensaver, true)` and `(…, false)` return `Ok` within a short own limit, go over Companion, and Companion stays open; fails without 1.1

## 3. Release notes and checks

- [x] 3.1 `CHANGELOG.md` entry under Unreleased
- [x] 3.2 Run the verification lines of the project context
- [x] 3.3 Test with a real Apple TV on tvOS 27.3: `key(Key::Screensaver, true)` and `(…, false)` return at once, the screensaver starts, the connection stays open; name the model and tvOS version in the pull request
- [x] 3.4 `npx -y @fission-ai/openspec@2.4.1 validate screensaver-queued-only --strict --no-interactive` passes
