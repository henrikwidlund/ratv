# Proposal

## Why

A host that maps an empty form field to `ClientOptions::airplay_password = Some("")` sends a
wrong password with each MRP connect to a device that asks for one. An Apple TV locked the
password check after 7 connects in a row with a wrong password. Not checked on a device: that an
empty password counts as one of these tries. Pairing already refuses an empty password
(`PinPrompt::finish_with_password`); the connect sends it.

## What Changes

- Every connect call fails with `Error::InvalidArgument(Argument::Password)` before it opens a
  connection when `ClientOptions::airplay_password` is an empty text. This holds for Companion,
  MRP and `AppleTv`, as for a time limit of zero.
- The example `mrp` ignores an empty `AIRPLAY_PASSWORD`.
- The rustdoc of the option, of `Argument::Password` and of the connect calls names the rule.

Not a breaking change of the API: no signature changes. The result differs only for an empty
password: the connect failed with a password error of the device, or worked on a device without
a password, and fails before it sends.

Protocol messages: none are new or changed. Not checked: whether tvOS lets a user set an empty
AirPlay password. The settings screen of tvOS 27.3.1 was not tried for it.

No new dependency.

## Capabilities

### New Capabilities

### Modified Capabilities

- `connection-lifecycle`: a connect with an empty AirPlay password is refused before it sends.
- `error-model`: `InvalidArgument` also covers an empty AirPlay password of the connect options.

## Impact

- Code: `crates/ratv/src/options.rs` (`ClientOptions::check`, docs, unit test),
  `crates/ratv/src/lib.rs` (doc of `check_password`), `crates/ratv/src/error.rs`
  (`Argument::Password` doc), the connect docs in `crates/ratv/src/mrp.rs`,
  `crates/ratv/src/apple_tv.rs` and `crates/ratv/src/companion/client.rs`.
- Tests: `crates/ratv/tests/companion.rs`, `crates/ratv/tests/mrp.rs`, `crates/ratv/tests/both.rs`.
- Fuzz: none. No parser changes.
- Allocation tests: none. The check runs once for each connect and does not allocate.
- Examples: `crates/ratv/examples/mrp.rs`.
- Docs: `crates/ratv/README.md`, `CHANGELOG.md`.
