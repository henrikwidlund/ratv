# Tasks

## 1. Code

- [x] 1.1 Companion `double_tap`: tag the error of the first down event; disarm the guard when it is not sent
- [x] 1.2 `turn_on`: fail with `Error::Closed` before the wait when the connection is closed
- [x] 1.3 `turn_off`: keep a known sleep start (`get_or_insert_with`); `turn_on` clears it when its press works
- [x] 1.4 `refresh`: pass the power state answer to the connect path that stores it
- [x] 1.5 `write_label`: cut at `floor_char_boundary(63)`
- [x] 1.6 Rustdoc: `double_tap`, `turn_on`, `refresh`, `last_power_state`, `write_name`

## 2. Tests

- [x] 2.1 `crates/ratv/tests/companion.rs` `double_tap_not_pressed_sends_no_release`: with a full outbox, no up event is sent; fails without 1.1
- [x] 2.2 `turn_on_closed_fails_at_once`: after `turn_off` and `close`, `turn_on` fails with `Closed` in under 1 s; fails without 1.2
- [x] 2.3 `turn_off_keeps_known_sleep_start`: asleep event, 4 s, `turn_off`, then `turn_on` ends 6 s after the event; fails without 1.3
- [x] 2.4 `turn_off_after_turn_on_starts_new_sleep`: `turn_off`, `turn_on`, `turn_off`, `turn_on`: the second wait is 6 s from the second `turn_off`; fails without the clear in 1.3
- [x] 2.5 `refresh_power_answer_sets_last_power_state`: unknown connect answer, then the refresh answer sets the state; fails without 1.4
- [x] 2.6 `crates/ratv-discovery/src/dns.rs` `long_label_is_cut_at_char_boundary` and proptest `label_is_a_utf8_prefix`; fail without 1.5
- [x] 2.7 Fuzz: `fuzz/fuzz_targets/dns.rs` already calls `write_label` through the follow-up queries; no change

## 3. Docs, release notes and checks

- [x] 3.1 ADR 0033 supersedes ADR 0021; ADR index updated
- [x] 3.2 `CHANGELOG.md` entries
- [x] 3.3 Run the verification lines of the project context
- [x] 3.4 Test with a real Apple TV on tvOS 27.3: with the device asleep from another remote for 4 s, `turn_off` and then `turn_on` wake it about 6 s after the sleep started; name the model and tvOS version in the pull request
- [x] 3.5 `npx -y @fission-ai/openspec@2.4.1 validate companion-power-and-tap-fixes --strict --no-interactive` passes
