# Tasks

## 1. Code

- [x] 1.1 `Shared::clicked` in `crates/ratv/src/companion/client.rs`: `Sleep` sets the start, `Wake` 6 s or more after the start clears it
- [x] 1.2 `companion::Client::press` calls it after the click works; `turn_on` and `turn_off` rely on `press`
- [x] 1.3 Rustdoc of `companion::Client::press`, `companion::Client::turn_on`, `Shared::asleep_at` and `AppleTv::press`

## 2. Tests

- [x] 2.1 Unit test `clicks_set_and_clear_sleep_start`
- [x] 2.2 `turn_on_waits_after_sleep_key` and `wake_key_clears_sleep_start` in `crates/ratv/tests/companion.rs`; fail without 1.2
- [x] 2.3 `early_wake_key_keeps_sleep_start`: an early `Wake` press keeps the start
- [x] 2.4 Fuzz: no parser changes; no change

## 3. Docs, release notes and checks

- [x] 3.1 `CHANGELOG.md` entry
- [x] 3.2 Run the verification lines of the project context
- [x] 3.3 `npx -y @fission-ai/openspec@2.4.1 validate press-sleep-start --strict --no-interactive` passes
- [x] 3.4 Test with a real Apple TV: `press(Key::Sleep)`, then `turn_on`; the device wakes
