# Tasks

## 1. Protocol crate (`ratv-airplay`)

- [x] 1.1 Add `md-5` (MIT OR Apache-2.0) to the workspace manifest and to `crates/ratv-airplay/Cargo.toml`, in a release that uses `digest` 0.11: the lock file keeps one version of `digest`, `fuzz/Cargo.lock` is updated, `cargo deny check` passes for the workspace and for `fuzz/Cargo.toml`, the build with the minimum supported Rust version passes; turn on the feature of `md-5` that clears its state, if it has one
- [x] 1.2 `Error::PasswordRequired` and `Error::PasswordRejected` in `crates/ratv-airplay/src/error.rs`, with rustdoc
- [x] 1.3 `rtsp::Challenge` and `Challenge::parse` in `crates/ratv-airplay/src/rtsp.rs`, with rustdoc: the rules of the design (first header only, Digest scheme, quoted realm and nonce, no `qop`, no `opaque`, `algorithm` missing or `MD5`, other parameters ignored, limits)
- [x] 1.4 `Session::set_password`, with rustdoc; the hash and each temporary buffer that holds it are `Zeroizing`; `Session::rtsp` and `Session::feedback` add `Authorization` with the user name `AirPlay` when a password is set; hand-written `Debug` for `Session`
- [x] 1.5 Unit tests: parser (the header of the device, upper and lower case scheme, `qop`, `opaque`, other algorithm, `algorithm=MD5` quoted and not, an unknown parameter, two headers, Basic, missing or too long realm and nonce, bytes that are not printable ASCII); the response `1949323746fe6a43ef61f9606e7febea` for the example values of RFC 2069; the exact header text with the user name `AirPlay` (the values of the spec scenario "Known values"); an empty password gives a header; headers of SETUP, RECORD, TEARDOWN and feedback with and without a password; `Debug` of `Session`
- [x] 1.6 Allocation test in `crates/ratv-airplay/tests/allocations.rs`: a feedback request with a password allocates nothing after the first request, and the header value differs between two methods
- [x] 1.7 Fuzz: `fuzz/fuzz_targets/http.rs` calls `Challenge::parse` on each message; the target `challenge` (`fuzz/fuzz_targets/challenge.rs`) runs the parser on a header value, because the target `http` rarely builds a 401 response with a Digest header

## 2. Library crate (`ratv`), needs phase 1

- [x] 2.1 `ClientOptions::airplay_password: Option<SecretString>`, default `None`, with rustdoc and its default test in `crates/ratv/src/options.rs`; check that `ClientOptions` still derives `Debug` and `Clone`
- [x] 2.2 `airplay::connect` takes the password; on a challenge for the first SETUP it logs `password challenge` at `debug`, also when no password is set; then it sends the SETUP once more (next CSeq, same body), or fails with `PasswordRequired`; a 401 for a connect request with `Authorization` (second SETUP, RECORD, data stream SETUP) fails with `PasswordRejected`; `mrp::Client::connect` passes the option
- [x] 2.3 `Error::is_password_required` and `Error::is_password_rejected` with rustdoc; `Error::is_rejected` is true for both variants; rustdoc of `is_rejected`, `is_auth` and `is_transient` names them; unit tests of the helpers, also with `Status(401)`
- [x] 2.4 Fake AirPlay device in `crates/ratv/tests/support/mrp_device.rs`: a mode that asks for a password and checks the `Authorization` of every request, the CSeq and the body of the second SETUP; a mode that answers RECORD with 401 and one that answers the data stream SETUP with 401
- [x] 2.5 Tests in `crates/ratv/tests/mrp.rs` and `crates/ratv/tests/both.rs` for each scenario of the spec deltas: right password, later requests, no challenge, no password (TEARDOWN without `Authorization`), wrong password (no third SETUP, TEARDOWN), RECORD refused after the answer, data stream SETUP refused after the answer, `AppleTv` with Companion only, `connect_missing` with the password, challenge with another scheme, Digest challenge with `qop`
- [x] 2.6 Log test in `crates/ratv/tests/logs.rs` with `sensitive-logs` and trace logs: one line `password challenge` for each challenge, with and without a password set; no line holds the password, the hash or the header value; `Debug` of `ClientOptions` does not hold the password
- [x] 2.7 Existing MRP connect tests still pass

## 3. Device test, docs and checks, needs phases 1 and 2

- [x] 3.1 Test with a real Apple TV, tvOS 27.3.1, each run approved by the maintainer. With "Require Password" on: no password gives `PasswordRequired`; a wrong password gives `PasswordRejected`; the right password connects, now playing updates arrive for 60 s, close works. With the setting off: the option set, the connect works. Note the answers to the two Open Questions in `design.md` and change the design, the specs and the code if the device differs
- [x] 3.2 `refresh_probe` or `mrp` example: a way to give the password from the environment
- [x] 3.3 `crates/ratv/README.md` (connect section and tested devices) and `crates/ratv-airplay/README.md`
- [x] 3.4 `CHANGELOG.md` entry, with the note about `Status(401)`
- [x] 3.5 Run the verification lines of the project context
- [x] 3.6 `npx -y @fission-ai/openspec@2.4.1 validate airplay-password --strict --no-interactive` passes
