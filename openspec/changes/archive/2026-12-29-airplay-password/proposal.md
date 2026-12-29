# Proposal

## Why

When "Require Password" is on in the AirPlay settings of the Apple TV, MRP does not connect. The
device accepts pair-verify and then answers the first SETUP with status 401 and a Digest
challenge. The library has no way to take a password, so the connect fails with
`Error::Airplay(Status(401))`. `AppleTv::connect` then gives a handle with Companion only: no MRP
now playing, no artwork, no MRP commands. The error does not tell the caller that a password is
the cause.

Seen on an Apple TV 4K (AppleTV18,1) with tvOS 27.3.1 on 2026-12-29. pyatv issue 2970 reports the
same for AppleTV11,1 with tvOS 27.3.

## What Changes

- New option `ClientOptions::airplay_password` (`Option<SecretString>`), `None` by default.
- When the device answers the first SETUP of the MRP connect with status 401 and a Digest
  challenge, and the option is set, the library sends the SETUP again with an `Authorization`
  header. Every later request on the control connection carries the header too.
- Two new errors in `ratv_airplay::Error`: `PasswordRequired` (challenge, no password set) and
  `PasswordRejected` (status 401 after the answer with the password), and the helpers
  `Error::is_password_required` and `Error::is_password_rejected`.
- The password is never logged, also with `sensitive-logs`, and `Debug` of `ClientOptions` does
  not show it.

Not a breaking change: `ClientOptions` and `ratv_airplay::Error` are `#[non_exhaustive]`, and the
helpers are new methods. A caller that matched `Error::Airplay(Status(401))` for this case gets
`PasswordRequired` instead.

Protocol messages: RTSP `SETUP`, `RECORD`, `TEARDOWN` and `POST /feedback` on the AirPlay control
connection, with the headers `WWW-Authenticate` (from the device) and `Authorization` (from the
library), in the form of RFC 2069 Digest with MD5. Checked on tvOS 27.3.1: the challenge, and on
2026-12-29 the answer with a password (`design.md`, Open Questions).

New dependency: `md-5` (RustCrypto), license MIT OR Apache-2.0, for `ratv-airplay`. Approved by
the maintainer on 2026-12-29. It is built only with the feature `mrp` of `ratv`, which turns on
`ratv-airplay`.

## Capabilities

### New Capabilities

### Modified Capabilities

- `mrp-connection`: the connect answers a password challenge of the device.
- `error-model`: `ratv_airplay::Error` gets `PasswordRequired` and `PasswordRejected`, and the
  error helpers cover them.
- `logging-and-privacy`: the AirPlay password is never logged and not shown by `Debug`.
- `quality-gates`: the fuzz crate gets the target `challenge`.

## Impact

- Code: `crates/ratv-airplay/src/rtsp.rs` (challenge parser, `Authorization` header),
  `crates/ratv-airplay/src/error.rs`, `crates/ratv/src/airplay.rs` (one retry of the first SETUP),
  `crates/ratv/src/options.rs` (the option), `crates/ratv/src/mrp.rs` (passes the option),
  `crates/ratv/src/error.rs` (`is_rejected`, the two helpers).
- Tests: unit tests in `ratv-airplay`, the fake AirPlay device in
  `crates/ratv/tests/support/mrp_device.rs`, tests in `mrp.rs`, `both.rs` and `logs.rs` of
  `crates/ratv/tests`.
- Allocation test: `crates/ratv-airplay/tests/allocations.rs`.
- Fuzz: `fuzz/fuzz_targets/http.rs` also runs the challenge parser; the new target `challenge` runs
  it on a header value.
- Examples: `refresh_probe` or `mrp` takes the password from the environment.
- Docs: rustdoc, `crates/ratv/README.md`, `crates/ratv-airplay/README.md`, `CHANGELOG.md`.
- Dependencies: `md-5` in the workspace manifest and in `crates/ratv-airplay/Cargo.toml`; both
  lock files change.
