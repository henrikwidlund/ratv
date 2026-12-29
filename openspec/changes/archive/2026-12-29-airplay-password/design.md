# Design

## Context

Current State Analysis at commit `055ef42`:

- `airplay::connect` (`crates/ratv/src/airplay.rs:55`) runs pair-verify, turns on encryption,
  sends the events SETUP (`:74`) and reads the port with `rtsp::event_port` (`:91`). Then it sends
  RECORD and the data stream SETUP together (`:100`, `:103`) and checks both answers (`:120`,
  `:121`). A failed step sends TEARDOWN (`:138`), but not after a stall (`:137`).
- `ClientOptions::connect_with_retry` (`crates/ratv/src/options.rs:153`) runs the whole AirPlay
  setup a second time when a step got no answer within `stall_timeout` and that time is below the
  step limit.
- `rtsp::check` (`crates/ratv-airplay/src/rtsp.rs:228`) turns every status other than 200 into
  `Error::Status`. No code reads `WWW-Authenticate`. `Session::rtsp` (`:195`) builds the headers
  of SETUP, RECORD and TEARDOWN from a fixed array of 6 entries; `Session::feedback` (`:182`)
  sends 2 headers. `Session` derives `Debug` (`:68`).
- On an open connection, `control_replies` (`crates/ratv/src/mrp.rs:2117`) only logs an answer
  with a status other than 200 at `debug`. The connection stays open.
- `ratv_airplay::Error` has 7 variants (`crates/ratv-airplay/src/error.rs:4`).
  `Error::is_rejected` is true for `Airplay(Status(_))` (`crates/ratv/src/error.rs:490`).
  `Error::is_auth` looks only at HAP errors (`:534`). `ratv` does not export
  `ratv_airplay::Error`.
- `ClientOptions` (`crates/ratv/src/options.rs:14`) has 15 public fields and derives `Debug` and
  `Clone` (`:12`). `mrp::Client::connect` (`crates/ratv/src/mrp.rs:822`) passes the timeouts and
  the identity to `airplay::connect` (`:853`, in `Client::start`).
- `ratv` exports `SecretString` and `ExposeSecret` (`crates/ratv/src/lib.rs:162`); `ratv-hap`
  exports `Zeroizing`.
- `ratv-airplay` depends on `ratv-codec`, `ratv-hap`, `bytes` and `thiserror`. No crate of the
  workspace has MD5. `ratv-hap` uses `sha2` 0.11; the lock file has `digest` 0.11.3.
- Device facts, Apple TV 4K (AppleTV18,1), tvOS 27.3.1, 2026-12-29, "Require Password" on, two
  runs of `refresh_probe` with valid credentials:
  - Companion connected and worked.
  - AirPlay pair-verify worked. The first SETUP (CSeq 2) got status 401 with
    `Server: AirTunes/1015.8.1`, `Content-Length: 0` and
    `WWW-Authenticate: Digest realm="airplay", nonce="<36 base64 characters>"`. The header had
    no `qop`, no `algorithm` and no `opaque`.
  - `AppleTv::connect` gave a handle with Companion only.
- From pyatv issue 2970 (AppleTV11,1, tvOS 27.3), not checked on our device: an answer in the
  RFC 2069 form with MD5 and the user name `pyatv` made the connect work, and a connection that
  was open before the setting was turned on kept working.
- Not checked: whether the device sends a new challenge for RECORD, the data stream SETUP or
  feedback requests; which user name iOS sends; pairing over AirPlay with the setting on; whether
  a release of `md-5` uses `digest` 0.11 and builds with Rust 1.100; that `SecretString` is
  `Clone` and hides its value in `Debug`; whether `md-5` has a feature that clears its state.

## Goals / Non-Goals

**Goals:**

- MRP connects to a device that requires the AirPlay password, when the caller gives the password.
- The caller can tell "password needed" and "password wrong" from other failures, with the crate
  `ratv` alone.

**Non-Goals:**

- Pairing over AirPlay while the setting is on: not checked on a device. `PairOptions` gets no
  password.
- A password prompt, storage of the password or a way to read the password from the device. The
  host owns these.
- `qop=auth`, SHA-256 Digest and Basic authentication: the device did not ask for them.
- A status 401 on an open connection (for example a changed nonce): not seen on a device. As
  today, the answer is logged at `debug` and the connection stays open. Decided by the maintainer
  on 2026-12-29.

## Decisions

- **The password is a connect option,** `ClientOptions::airplay_password: Option<SecretString>`.
  It is used by `mrp::Client::connect`, `AppleTv::connect` and `AppleTv::connect_missing`. The
  field exists in every feature set that has `ClientOptions` (`companion` or `mrp`); only the MRP
  connect reads it.
  Alternative: a field of `Credentials`. Rejected by the maintainer on 2026-12-29: it changes the
  credentials format, and a new password on the device would need a new credentials file.
- **The type is `SecretString`** (ADR 0036): the value is cleared on drop and `Debug` hides it,
  so `ClientOptions` keeps its derived `Debug` and `Clone`. Alternative: `Option<String>` with a
  hand-written `Debug` and a new ADR. Rejected by the maintainer on 2026-12-29.
- **MD5 comes from the crate `md-5`** (MIT OR Apache-2.0), a dependency of `ratv-airplay`, so it
  is built only with the feature `mrp` of `ratv`. Alternative: own MD5 code. Rejected by the
  maintainer on 2026-12-29.
- **The protocol crate parses and signs, the `ratv` crate decides.** `ratv-airplay` gets
  `rtsp::Challenge::parse(&Message) -> Option<Challenge<'_>>` and
  `Session::set_password(&mut self, challenge: &Challenge<'_>, password: &str)`. The session
  keeps the realm, the nonce and the hash `MD5(user:realm:password)` in `Zeroizing`; it does not
  keep the password. This hash can be used in place of the password for this device, so it is
  treated as a secret: each temporary buffer that holds it is `Zeroizing` too. `airplay::connect`
  reads the answer of the first SETUP, and on a challenge it calls `set_password` and sends the
  SETUP again, or fails.
- **Which challenge is answered:** status 401 and a `WWW-Authenticate` header with the scheme
  `Digest` (ASCII case ignored), a quoted `realm` and a quoted `nonce`, no `qop`, no `opaque`,
  and `algorithm` missing or `MD5` (case ignored, quoted or not). Only the first
  `WWW-Authenticate` header is read. Other parameters are ignored. The realm and the nonce must
  be printable ASCII without `"` and `\`, each at most 256 bytes. A 401 answer to a request that
  carried `Authorization` is not a password challenge. Every other 401 for a request without
  `Authorization` stays `Error::Status(401)`: the library does not send a password answer to a
  scheme it does not know.
- **The answer** is the header
  `Authorization: Digest username="AirPlay", realm="<realm>", nonce="<nonce>", uri="<uri>", response="<hex>"`
  with `response = MD5(HA1:nonce:HA2)`, `HA1 = MD5(user:realm:password)` and
  `HA2 = MD5(method:uri)`. Each inner MD5 is written as 32 lower-case hex characters before it is
  joined, and the response is 32 lower-case hex characters.
- **One retry per connect try, only for the first SETUP.** The second SETUP is a new request: the
  next CSeq and the same body (the same session UUID). The device evidence shows the challenge
  there. A 401 for a connect request that carried `Authorization` is `PasswordRejected`. This
  also covers a 401 for RECORD or the data stream SETUP, which are sent together; the device test
  tells whether the device sends a new challenge there (Open Questions). When the setup runs a
  second time after a stall (`connect_with_retry`), the new try starts without a password answer
  and can use its own retry.
- **Every later request carries `Authorization`,** computed for its own method and URI: SETUP,
  RECORD and TEARDOWN with the session URL, feedback with `/feedback`. This is the plain RTSP
  Digest rule and what pyatv does.
- **User name:** the constant `AirPlay`. The header needs a user name; the device did not name
  one, and the value that iOS sends is not known (ADR 0046 does not cover the RTSP layer; no
  value of iOS is claimed here). The report says that `pyatv` works, so the device may ignore the
  value. The device test checks it (Open Questions).
- **Errors:** `ratv_airplay::Error::PasswordRequired` and `PasswordRejected`, only from the
  connect. They are wrapped in `Error::Airplay` like every AirPlay error. `is_rejected` is true
  for both. `is_auth` stays false: its doc tells the caller to pair again, which does not help
  here. `is_transient` is false. Alternative: one variant with a flag. Rejected: a host shows two
  different texts ("enter the password", "wrong password").
- **Two helpers on `ratv::Error`:** `is_password_required` and `is_password_rejected`, so a host
  does not need `ratv-airplay` as its own dependency. Like the variant `Airplay`, they exist only
  with the feature `mrp`; the spec delta of `error-model` states this, so
  `build-features-and-platforms` gets no delta. Alternatives: export
  `ratv_airplay::Error`, or only document it. Rejected by the maintainer on 2026-12-29.
- **`AppleTv::connect` keeps its rule:** one protocol that fails does not fail the connect. The
  host reads `connect_error(Protocol::Mrp)`, sets the option and calls `connect_missing`.
- **No validation of the password.** It is only hashed, never put into a header, so every string
  is safe to use. An empty string is hashed as it is.
- **Privacy:** `Session` gets a hand-written `Debug` without the hash and without the header
  buffer. One `debug` line `password challenge` with no values for each password
  challenge, also when no password is set. The password, the hash and the
  header value are never logged.
- **No allocation per request.** The session keeps one `String` for the header value and writes
  into it again for each request. The first request after `set_password` allocates it once. The
  hashes use arrays on the stack.

Public API, additive:

```rust
#[non_exhaustive]
pub struct ClientOptions {
    // ...
    /// AirPlay password of the device ("Require Password" in its AirPlay
    /// settings). Used by the MRP connect. `None` by default.
    pub airplay_password: Option<SecretString>,
}

impl Error {
    /// True if the device asks for the AirPlay password and none is set.
    #[cfg(feature = "mrp")]
    pub const fn is_password_required(&self) -> bool;
    /// True if the device did not accept the AirPlay password.
    #[cfg(feature = "mrp")]
    pub const fn is_password_rejected(&self) -> bool;
}

// ratv_airplay
#[non_exhaustive]
pub enum Error {
    // ...
    /// The device asks for the AirPlay password and none is set.
    PasswordRequired,
    /// The device did not accept the AirPlay password.
    PasswordRejected,
}

pub mod rtsp {
    /// Digest challenge of a 401 response.
    pub struct Challenge<'a> { /* realm, nonce */ }
    impl<'a> Challenge<'a> {
        pub fn parse(resp: &'a Message) -> Option<Self>;
    }
    impl Session {
        pub fn set_password(&mut self, challenge: &Challenge<'_>, password: &str);
    }
}

// A host: connect without a password, then ask the user and connect MRP.
if tv.connect_error(Protocol::Mrp).is_some_and(Error::is_password_required) {
    options.airplay_password = Some(SecretString::from(password));
    // tv.connect_missing(...) with `options`
}
```

The usage lines show the shape only; the arguments of `connect_missing` stay as they are.

Bounds:

- The challenge header is part of the message head, which is limited to `http::MAX_HEAD_LEN`
  (16 KiB). The realm and the nonce are copied once; each is limited to 256 bytes. A longer value
  makes the challenge not usable, and the connect fails with `Status(401)`.
- One retry per connect try. The retry uses the step timeout of every connect step, so each try
  takes at most one more step time.

## Risks / Trade-offs

Failure Mode Analysis:

- [Wrong password] → The device answers 401 again; `PasswordRejected`; no third SETUP in that
  try, so a wrong password cannot cause a loop of requests.
- [The device sends a challenge for RECORD or the data stream SETUP with a new nonce] → The
  connect fails with `PasswordRejected` although the password is right. The device test checks
  this before the code is final; if the device does it, the design is changed first.
- [The device answers a feedback request on an open connection with 401] → As today: logged at
  `debug`, the connection stays open until the device closes it or stops answering. Not seen.
- [Malformed or hostile `WWW-Authenticate`] → The parser reads a bounded header, takes only
  printable ASCII, and gives `None` for everything else. The fuzz target `http` runs it on every
  message.
- [A device that is not the paired one asks for the password] → The challenge is read only after
  pair-verify, on the encrypted control connection. The password itself is never sent.
- [MD5 is weak] → The device chooses the algorithm. The exchange runs inside the encrypted
  connection, so the response is not on the network in clear text.
- [The password in a log or in `Debug`] → `SecretString` in the options, hand-written `Debug`
  for `Session`; a test with `sensitive-logs` and trace logs checks that no line holds the
  password, the hash or the header value.
- [The password or its hash stays in memory] → `SecretString` and `Zeroizing` clear them on
  drop. The header buffer holds only the response, which is bound to one nonce.
- [Public API] → One additive field, two additive variants and two additive methods. A caller
  that matched `Status(401)` for this case gets `PasswordRequired` now; the CHANGELOG names it.
- [Allocation on the feedback path, every 2 s] → None after the first request: the header value
  is written into a kept buffer. An allocation test checks it.
- [New dependency] → `md-5` has no C code. Task 1.1 checks that the lock file keeps one version
  of `digest` and that the build with the minimum supported Rust version passes.

## Migration Plan

Verification:

- Unit tests in `ratv-airplay`: the challenge parser, the response for the example values of
  RFC 2069 (`1949323746fe6a43ef61f9606e7febea`; the value printed in the RFC is wrong), the
  headers of each request with and without a password.
- Tests against the fake AirPlay device in `crates/ratv/tests/mrp.rs` and
  `crates/ratv/tests/both.rs`: the scenarios of the spec deltas. The fake device gets a mode that
  asks for a password and checks each `Authorization`.
- Fuzz: `fuzz/fuzz_targets/http.rs` calls `Challenge::parse` on each message, and the target
  `challenge` runs it on a header value.
- Allocation test for a feedback request with a password.
- Feature sets: the default set and the CI feature loop.
- Test with a real Apple TV (tvOS 27.3.1), with the approval of the maintainer for each run.
  With "Require Password" on: no password, a wrong password, the right password, then 60 s of
  open connection with now playing updates, then close. With the setting off: the option set, the
  connect works. The password is given in the environment or in a file that git ignores, never
  in a committed file. The feature is released only after this test passed (ADR 0019).

Rollback: the option is `None` by default, so a caller that does not set it gets the behavior of
today, with a clearer error.

## Open Questions

- Does the device accept the user name `AirPlay`? If not, the device test tries the client name
  and then the value of the report, and the design names the result.
- Does the device send a new challenge for RECORD, the data stream SETUP or feedback requests?
  The device test with the right password answers it.

Both are answered by task 3.1, before the code is final. They do not block the start.

Answers from the device test, Apple TV 4K (AppleTV18,1), tvOS 27.3.1 (build 24K330), 2026-12-29,
"Require Password" on:

- The device accepts the user name `AirPlay`: the second SETUP with the answer got status 200.
- The device sent no new challenge: RECORD and the data stream SETUP got status 200, and no
  feedback request got an error status in 60 s of open connection. TEARDOWN closed the session.
- Without a password, the connect failed with `PasswordRequired`. With a wrong password, the
  second SETUP got status 401 and the connect failed with `PasswordRejected`.
- With "Require Password" off and the option set, the device sent no challenge and the connect
  worked.
