# Proposal

## Why

When "Allow Access" in the AirPlay settings of the Apple TV is "Only People Sharing This Home",
the device refuses a client that is not in the home. A host cannot tell this from the errors of
today:

- An MRP connect with stored credentials fails with
  `Error::Hap(UnexpectedState { expected: 2, got: None })`.
- The start of a Companion pairing fails with a pairing step error whose source says that the
  field `_pd` is missing. The reply of the device holds an error code and the text
  `Non-home access not allowed`, but the library does not read them.
- The start of an AirPlay pairing fails with `Error::Airplay(Status(403))`.

No helper of `Error` is true for all three, so a host cannot tell the user to change the setting.
The device shows no PIN, no dialog and no message.

Seen on an Apple TV 4K (AppleTV18,1), tvOS 27.3.1, on 2026-12-30 (two runs of the probe
`pairing_disabled_probe`). bunatv has no code for this case. pyatv reads the AirPlay TXT value
`acl` `1` as "pairing disabled", and turns every status 403 into a general authentication error;
it has no typed error for the setting.

## What Changes

- New error `ratv_airplay::Error::AccessDenied`.
- An MRP connect fails with `Error::Airplay(AccessDenied)` when the device answers pair-verify M1
  with status 200 and an empty body.
- The start of an AirPlay pairing (`ratv::mrp::pair`) fails with `Error::Airplay(AccessDenied)`
  when the device answers a request of the start with status 403.
- `ratv_companion::pairing::decode` returns the device error (`Error::Device` with the code, the
  domain and the message) for a pairing reply that has no pairing data but has `_ec` or `_em`.
  `decode_reply` returns this error as it is.
- New helper `Error::is_access_denied`: true for `Error::Airplay(AccessDenied)` and for a
  Companion pairing step that failed with the device error code 58760.
- Docs: the README and the rustdoc name the setting, the helper and `Device::pairing_disabled`.
- The probe `pairing_disabled_probe` logs the helper and the answer of each AirPlay request.

Not a breaking change: the variant and the helper are new, and `ratv_airplay::Error` and
`ratv_companion::Error` are `#[non_exhaustive]`. A caller that matched
`Error::Airplay(Status(403))` for the pairing start, `Error::Hap(UnexpectedState { .. })` for the
MRP connect, or `PairingReply` with `InvalidField("_pd")` for the Companion pairing start gets the
new errors instead.

Protocol messages: HAP pair-verify M1 over AirPlay (`POST /pair-verify`) and its answer; `POST
/pair-pin-start` and HAP pair-setup M1 over AirPlay (`POST /pair-setup`) and the answer status
403; HAP pair-setup M1 over Companion (`PS_Start` frame) and the reply frame with the OPACK keys
`_ec` and `_em`. Checked with tvOS 27.3.1 on the device named above. Must be checked: the code
against the device, and which of the two requests of the AirPlay pairing start gets status 403
(`design.md`, Open Questions).

No new dependency.

## Capabilities

### New Capabilities

### Modified Capabilities

- `error-model`: `ratv_airplay::Error` gets `AccessDenied`, `Error` gets `is_access_denied`, and
  `is_rejected` is true for the new variant.
- `hap-pairing`: a Companion pairing reply with a device error gives that error; the AirPlay
  pairing start gives `AccessDenied` for status 403.
- `mrp-connection`: an empty answer to pair-verify M1 fails the connect with `AccessDenied`.

## Impact

- Code: `crates/ratv-airplay/src/error.rs` (the variant), `crates/ratv/src/airplay.rs` (the empty
  pair-verify answer), `crates/ratv/src/mrp.rs` (status 403 at the pairing start),
  `crates/ratv-companion/src/pairing.rs` (the device error), `crates/ratv/src/error.rs`
  (`is_access_denied`, `is_rejected`).
- Tests: the fake devices in `crates/ratv/tests/support`, tests in `companion.rs`, `mrp.rs` and
  `both.rs` of `crates/ratv/tests`, unit tests in `crates/ratv/src/error.rs` and
  `crates/ratv-companion/src/pairing.rs`.
- Fuzz: `fuzz/fuzz_targets/companion.rs` calls `pairing::decode` and `pairing::decode_reply`; its
  check is updated for the new result.
- Allocation tests: none. Pairing and connect are not hot paths.
- Examples: `crates/ratv/examples/pairing_disabled_probe.rs`.
- Docs: rustdoc, `README.md` and `crates/ratv/README.md` (the same text), `CHANGELOG.md`.
