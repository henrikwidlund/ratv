# Proposal

## Why

When "Require Password" is on in the AirPlay settings of the Apple TV, a host cannot pair. The
device accepts the start of pair-setup but shows no PIN. The secret of the pairing is then the
AirPlay password. `PinPrompt::finish` refuses every text that is not only digits, and the device
refuses a password of digits only as too simple, so no call of the library can finish the pairing.

A host also cannot tell when the device has locked the password check. After 7 connects with a
wrong password, the device answered the next connect with status 453. The library reports it as
`Error::Airplay(Status(453))`, and no helper is true for it.

Seen on an Apple TV 4K (AppleTV18,1) on 2026-12-30. tvOS 27.3.1 is from an earlier note and was
not read again on that day. bunatv and pyatv have no code that pairs with a password.

## What Changes

- New `finish_with_password(self, password: &SecretString)` on `ratv::PinPrompt`,
  `ratv::companion::PinPrompt` and `ratv::mrp::PinPrompt`. It finishes pair-setup with the AirPlay
  password as the secret. It fails with `Error::InvalidArgument(Argument::Password)` and sends
  nothing when the password is empty.
- New value `Argument::Password`.
- `PinPrompt::finish` and `ratv::is_valid_pin` stay as they are.
- New error `ratv_airplay::Error::PasswordLocked`: the device answered a request of the MRP
  connect that carried the password answer with status 453. New helper
  `Error::is_password_locked`.
- The pairing password is never logged, also with `sensitive-logs`.
- Docs: no PIN on the screen while the setting is on; the password is the secret; a host reads
  `Device::airplay_password_required`; 7 wrong passwords lock the check.
- The example `airplay_password_probe` pairs with the password and is committed.

Not a breaking change: the methods and the helper are new, and `Argument` and
`ratv_airplay::Error` are `#[non_exhaustive]`. A caller that matched
`Error::Airplay(Status(453))` for a connect with a password gets `PasswordLocked` instead.

Protocol messages: HAP pair-setup M3 to M6 over Companion (`PS_Next` frames) and over AirPlay
(`POST /pair-setup`), with the password in place of the PIN in the SRP step. RTSP `SETUP` and
`RECORD` of the MRP connect with an `Authorization` header, and the answer status 453. Checked on
the device named above: Companion pairing with the password (1 run, with a local change), and
status 453 after 7 wrong passwords (1 run). Must be checked: AirPlay pairing with the password,
and a Companion connect with the new credentials (`design.md`, Open Questions).

No new dependency.

## Capabilities

### New Capabilities

### Modified Capabilities

- `hap-pairing`: pairing can finish with the AirPlay password.
- `error-model`: `ratv_airplay::Error` gets `PasswordLocked`, `Error` gets `is_password_locked`,
  and `Argument` gets `Password`.
- `mrp-connection`: status 453 for a connect request with the password answer fails the connect
  with `PasswordLocked`.
- `logging-and-privacy`: the pairing password is never logged.

## Impact

- Code: `crates/ratv/src/companion/pairing.rs`, `crates/ratv/src/mrp.rs` and
  `crates/ratv/src/apple_tv.rs` (the new method), `crates/ratv/src/lib.rs` (the check),
  `crates/ratv/src/error.rs` (`Argument::Password`, `is_password_locked`, `is_rejected`),
  `crates/ratv-airplay/src/error.rs` (the variant), `crates/ratv/src/airplay.rs` (status 453),
  `crates/ratv-hap/src/pair_setup.rs` (rustdoc only).
- Tests: the fake devices in `crates/ratv/tests/support`, tests in `companion.rs`, `mrp.rs`,
  `both.rs` and `logs.rs` of `crates/ratv/tests`, unit tests in `crates/ratv/src/error.rs` and
  `crates/ratv/src/lib.rs`.
- Fuzz: none. No parser changes.
- Allocation tests: none. Pairing and connect are not hot paths.
- Examples: `crates/ratv/examples/airplay_password_probe.rs` and its entry in
  `crates/ratv/Cargo.toml`.
- Docs: rustdoc, `README.md` and `crates/ratv/README.md` (the same text), `CHANGELOG.md`.
