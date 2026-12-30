# Tasks

## 1. Companion pairing reply with a device error

- [x] 1.1 `pairing::decode` in `crates/ratv-companion/src/pairing.rs`: a dictionary without `_pd` data but with `_ec` or `_em` gives `Error::Device` (code 0, empty domain and empty message when missing); `decode_reply` returns `Error::Device` as it is; rustdoc of both and the module comment name it
- [x] 1.2 Unit tests in `crates/ratv-companion/src/pairing.rs`: the captured 40 bytes (code 58760, empty domain, message `Non-home access not allowed`) with `decode` and `decode_reply`, the `_ec` value read with `ratv-codec`; only `_em`; `_pd` with `_ec`; no `_pd`, no `_ec` and no `_em` stays `InvalidField("_pd")` inside `PairingReply`
- [x] 1.3 `fuzz/fuzz_targets/companion.rs`: the check of `decode_reply` against `decode` holds for a `Device` error; the target builds; the reach of the check is proved as CONTRIBUTING.md says (a temporary `panic!` in the `Device` arm, 5 runs of 60 s, each with a new empty folder)

## 2. AirPlay access denied, file-disjoint from phase 1

- [x] 2.1 `Error::AccessDenied` in `crates/ratv-airplay/src/error.rs`, with rustdoc and the error text
- [x] 2.2 `airplay::verify` in `crates/ratv/src/airplay.rs`: status 200 with an empty body for pair-verify M1 gives `AccessDenied`, no M3 is sent, the connection closes as for every failed pair-verify; the rustdoc of `connect` and `verify` names it
- [x] 2.3 `pair_inner` in `crates/ratv/src/mrp.rs`: status 403 for `POST /pair-pin-start` or pair-setup M1 gives `AccessDenied`; later steps keep `Status(403)`; the rustdoc of `mrp::pair` names it
- [x] 2.4 The fake AirPlay device in `crates/ratv/tests/support/mrp_device.rs` can answer pair-verify M1 with status 200 and no body, and each request of the pairing start with a chosen status
- [x] 2.5 Tests in `crates/ratv/tests/mrp.rs` for each scenario of the `mrp-connection` delta and of the requirement "The AirPlay pairing start is refused with status 403" (403 for `pair-pin-start`, 403 for M1, 500 at the start, 403 for M3)

## 3. Helper, needs phases 1 and 2

- [x] 3.1 `Error::is_access_denied` in `crates/ratv/src/error.rs` with rustdoc (the setting, the three failures, the device model and tvOS version, `Device::pairing_disabled`, pairing again does not help); a private constant for the code 58760; `is_rejected` is true for `Airplay(AccessDenied)`; rustdoc of `is_rejected` and `is_auth` names it
- [x] 3.2 Unit tests in `crates/ratv/src/error.rs` for each scenario of the `error-model` delta, also `is_auth`, `is_transient` and `is_rejected` for both forms
- [x] 3.3 A test in `crates/ratv/tests/companion.rs` with its own fake device for the scenario "Reply of a device that allows only its home" with the captured bytes, and `is_access_denied`
- [x] 3.4 Tests in `crates/ratv/tests/both.rs`: `AppleTv::connect` with both protocols and an empty pair-verify answer (Companion only, `connect_error` for MRP), and `ratv::pair` over AirPlay with status 403 at the start

## 4. Device test, docs and checks, needs phases 1 to 3

- [x] 4.1 `crates/ratv/examples/pairing_disabled_probe.rs`: each result line logs `is_access_denied`; the raw step logs the status of `POST /pair-pin-start` and of pair-setup M1 on one connection
- [x] 4.2 Test with a real Apple TV, each run approved by the maintainer, "Allow Access" set to "Only People Sharing This Home": the probe. `is_access_denied` is true for the MRP connect, the Companion pairing start and the AirPlay pairing start; with the setting back both connects work. Note the model, the tvOS version and the answer to the Open Question in `design.md`; change the design, the specs and the code if the device differs
- [x] 4.3 `crates/ratv/README.md` (Apple TV setup, Pair, tested devices): `Error::is_access_denied` next to `Device::pairing_disabled`; the README doctest passes
- [x] 4.4 `CHANGELOG.md` entry, with the note about the three errors that a caller no longer gets
- [x] 4.5 Run the verification lines of the project context
- [x] 4.6 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate home-only-access-error --strict --no-interactive` passes

## Workflow follow-up

- Archive the change in its own commit right after the work commit, when no device task is open.
- Tell the Apple TV driver session the commit and the API, also `Device::pairing_disabled` from `0aaf061`.
