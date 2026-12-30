# Tasks

## 1. Pairing with the password

- [x] 1.1 `Argument::Password` in `crates/ratv/src/error.rs` with rustdoc and the text `password`; the unit test of the argument texts covers it
- [x] 1.2 A check for the pairing password in `crates/ratv/src/lib.rs` (not empty, else `InvalidArgument(Argument::Password)`), with a unit test
- [x] 1.3 `finish_with_password(self, password: &SecretString)` on `companion::PinPrompt`, `mrp::PinPrompt` and `ratv::PinPrompt`, with rustdoc: when to use it, the empty rule, the prompt is used up, what is not known about a wrong password; it logs `password accepted` at `debug`; `finish` and `finish_with_password` share the steps after the check
- [x] 1.4 Rustdoc of `finish` (three types), of `ratv::is_valid_pin`, of the `pair` functions and of the prompt types names the password case; rustdoc of `NeedPin::submit_pin` in `crates/ratv-hap/src/pair_setup.rs` says that the value can be the AirPlay password
- [x] 1.5 The fake devices in `crates/ratv/tests/support/companion_device.rs` and `crates/ratv/tests/support/mrp_device.rs` can expect a password in place of the PIN
- [x] 1.6 Tests in `crates/ratv/tests/companion.rs` and `crates/ratv/tests/mrp.rs` for each scenario of the `hap-pairing` delta: the right password over Companion and over AirPlay (credentials, the pairing name in each AirPlay request), a password of digits only, a wrong password (device error), an empty password (nothing sent after M1); a test in `crates/ratv/tests/both.rs` for `ratv::PinPrompt::finish_with_password`
- [x] 1.7 Log test in `crates/ratv/tests/logs.rs` with `sensitive-logs` and trace logs: a pairing with `finish_with_password` logs `password accepted`, and no line holds the password

## 2. Lock of the password check, file-disjoint from phase 1 except `crates/ratv/src/error.rs`

- [x] 2.1 `Error::PasswordLocked` in `crates/ratv-airplay/src/error.rs`, with rustdoc
- [x] 2.2 `crates/ratv/src/airplay.rs`: status 453 for a connect request that carried the password answer gives `PasswordLocked`; status 453 without an answer stays `Status(453)`; the rustdoc of `connect` names it
- [x] 2.3 `Error::is_password_locked` in `crates/ratv/src/error.rs` with rustdoc (what was seen on the device, no lock time); `is_rejected` is true for the variant; rustdoc of `is_rejected`, `is_password_rejected` and `ClientOptions::airplay_password` names it; unit tests of the helper, also with `Status(453)` and `PasswordRejected`
- [x] 2.4 Tests in `crates/ratv/tests/mrp.rs` and `crates/ratv/tests/both.rs` with the fake AirPlay device for each scenario of the `mrp-connection` delta: second SETUP with 453 (no third SETUP, TEARDOWN), RECORD with 453 after the answer, 453 with no challenge, `AppleTv` with Companion only

## 3. Device test, probe, docs and checks, needs phases 1 and 2

- [x] 3.1 `crates/ratv/examples/airplay_password_probe.rs`: mode `pair` pairs over Companion with `AIRPLAY_PASSWORD` and `finish_with_password`, connects Companion and MRP with the new credentials, then pairs over AirPlay with the password into a second credentials file and connects MRP with it; the file comment has the command lines; the probe and its `[[example]]` entry in `crates/ratv/Cargo.toml` are committed
- [x] 3.2 Test with a real Apple TV, each run approved by the maintainer, "Require Password" on: the probe mode `pair`. Note the model, the tvOS version and the answers to the two Open Questions in `design.md`; change the design, the specs and the code if the device differs
- [x] 3.3 `crates/ratv/README.md` (Apple TV setup, Pair, Connect, tested devices): no PIN while the setting is on, the password is the secret, `Device::airplay_password_required`, `finish_with_password`, the lock after 7 wrong passwords and `is_password_locked`; the README doctest passes
- [x] 3.4 `CHANGELOG.md` entry, with the note about `Status(453)`
- [x] 3.5 Run the verification lines of the project context
- [x] 3.6 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate pair-with-airplay-password --strict --no-interactive` passes

## Workflow follow-up

- Archive the change in its own commit right after the work commit, when no device task is open.
- Tell the Apple TV driver session the commit and the API.
