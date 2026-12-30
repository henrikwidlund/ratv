# Tasks

## 1. The check

- [x] 1.1 `ClientOptions::check` in `crates/ratv/src/options.rs` fails with `Argument::Password` for an empty `airplay_password`; the docs of the struct and of the option state the rule
- [x] 1.2 Unit test `check_refuses_an_empty_airplay_password`
- [x] 1.3 Docs: `Argument::Password` in `crates/ratv/src/error.rs`, `check_password` in `crates/ratv/src/lib.rs`, the connect calls in `crates/ratv/src/mrp.rs`, `crates/ratv/src/apple_tv.rs` and `crates/ratv/src/companion/client.rs`

## 2. Tests, example, docs and checks

- [x] 2.1 Tests against the fake devices: one case with an empty password in `zero_time_limits_are_refused` of `crates/ratv/tests/companion.rs`, `crates/ratv/tests/mrp.rs` and `crates/ratv/tests/both.rs`
- [x] 2.2 `crates/ratv/examples/mrp.rs` ignores an empty `AIRPLAY_PASSWORD`
- [x] 2.3 `CHANGELOG.md` and `crates/ratv/README.md`: the text on `ClientOptions::airplay_password` states the rule
- [x] 2.4 Run the verification lines of the project context
- [x] 2.5 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate refuse-empty-airplay-password --strict --no-interactive` passes

## Workflow follow-up

- Archive the change in its own commit right after the work commit.
- Tell the Apple TV driver session the commit and the changed result.
