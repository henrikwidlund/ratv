# Design

## Context

See `proposal.md` for the reason. Current State Analysis at commit `caf5c57`:

- Three prompt types finish a pairing: `companion::PinPrompt<S>`
  (`crates/ratv/src/companion/pairing.rs:15`), `mrp::PinPrompt` (`crates/ratv/src/mrp.rs:431`)
  and `ratv::PinPrompt` (`crates/ratv/src/apple_tv.rs:148`), which holds one of the two. Each has
  one way to finish: `finish(self, pin: &str)` (`pairing.rs:91`, `mrp.rs:492`, `apple_tv.rs:162`).
- Both `finish_inner` functions call `crate::check_pin` first (`pairing.rs:97`, `mrp.rs:498`).
  `check_pin` (`crates/ratv/src/lib.rs:142`) fails with `InvalidArgument(Argument::Pin)` unless
  `is_valid_pin` (`lib.rs:136`) is true: not empty and only ASCII digits.
- Both then call `NeedPin::submit_pin` (`crates/ratv-hap/src/pair_setup.rs:71`), which takes any
  `&str` and uses its bytes as the SRP password. `ratv-hap` has no digit rule.
- `mrp::pair` sends `POST /pair-pin-start` before pair-setup M1 (`mrp.rs:473`).
- `Argument` has 14 values (`crates/ratv/src/error.rs:4`) and is `#[non_exhaustive]`.
- `ratv_airplay::Error` has 9 variants (`crates/ratv-airplay/src/error.rs:4`) and is
  `#[non_exhaustive]`.
- `airplay::password_rejected` (`crates/ratv/src/airplay.rs:53`) turns `Status(401)` into
  `PasswordRejected` when the requests carry the password answer. It is used for the answer of
  the events SETUP (`:106`), RECORD (`:135`) and the data stream SETUP (`:136`). Every other
  status stays `Status`.
- `Error::is_rejected` (`error.rs:485`) is true for `Airplay(Status(_))`, `PasswordRequired` and
  `PasswordRejected`. `is_password_required` (`:507`) and `is_password_rejected` (`:517`) exist
  with the feature `mrp`.
- The fake devices pair with a fixed PIN: `PairSetupServer::new(.., PIN, ..)` in
  `crates/ratv/tests/support/companion_device.rs:1265` and
  `crates/ratv/tests/support/mrp_device.rs:1253`.
- `crates/ratv/examples/airplay_password_probe.rs` and its `[[example]]` entry are in the working
  tree and not committed. Its mode `pair` asks for a PIN.
- Device facts, Apple TV 4K (AppleTV18,1), 2026-12-30, each run started by the maintainer. tvOS
  27.3.1 is from an earlier note and was not read again. "Require Password" on unless stated:
  - Companion pairing (3 runs) and AirPlay pairing (1 run): the device answered pair-setup M1
    with a valid M2, sent no error status, and showed no PIN and no dialog.
  - Setting off, Companion pairing (1 run): the PIN showed and pairing worked.
  - Companion pairing with the AirPlay password in place of the PIN (1 run, with a local change
    that let any text pass the check): pairing finished. An MRP connect with these credentials
    and the password worked.
  - Connects 1 to 7 with a wrong password: `PasswordRejected` each. Connect 8: status 453.
    3 connects with no password, 8 s later: `PasswordRequired` each. So the device still sent
    the challenge, and status 453 came for a request with the password answer.
  - About 12 minutes later, after the setting was turned off and on with a new password, a
    connect with the right password worked.
  - The maintainer reports: the user chooses the password, and the device refuses a password of
    digits only as too simple.
- Public sources, read on 2026-12-30: bunatv and pyatv have no code that pairs with a password
  and none that handles status 453. A comment on pyatv issue 2912 says that an Apple TV 3
  answers 453 when another AirPlay session is active; not checked on tvOS.
- Not checked: AirPlay pairing with the password as the secret; a Companion connect with
  credentials from a password pairing; what the device answers to a wrong password in pairing,
  and whether it counts toward the lock; how long the lock lasts; whether the right password
  gets status 453 during the lock; which of the requests got status 453 (the second SETUP is
  the first request with the answer).

## Goals / Non-Goals

**Goals:**

- A host can pair with a device that requires an AirPlay password, with the released API.
- A host can tell "the password check is locked" from "the password is wrong" and from other
  status errors, with the crate `ratv` alone.

**Non-Goals:**

- A way to tell before `pair` returns that the device shows no PIN. The device sends the same M2
  in both cases. The host reads `Device::airplay_password_required` from the scan.
- A new name for `PinPrompt`. The type also carries the password pairing; a rename breaks every
  caller.
- A wait or a retry after `PasswordLocked`. The time of the lock is not known (ADR 0010: the
  caller owns reconnects).
- A wrong-password count in the library.
- Status 453 during pairing or on an open connection: not seen on the device.

## Decisions

- **A second method, `finish_with_password`,** on all three prompt types. Decided by the
  maintainer on 2026-12-30. `finish(pin)` keeps its digit rule, which stops a typo before it
  costs a try on the device.
  Alternative: let `finish` take any text that is not empty. Rejected: it breaks the rule of
  `is_valid_pin`, removes the typo guard, and passes a secret as a plain `&str`.
  Alternative: `PairOptions::airplay_password` and a `finish` form without a value. Rejected:
  more API, and the host must know the password before it knows that it is needed.
- **The parameter is `&SecretString`** (ADR 0036, ADR 0040), the type of
  `ClientOptions::airplay_password`, so a host passes the same value to both.
- **Only an empty password is refused,** with the new `Argument::Password`. Nothing is sent, and
  the prompt is used up, as for a PIN that is not valid. The password is only used as bytes in
  the SRP step, never put into a header, so every other text is safe. A password of digits only
  is accepted: the device rule "too simple" is from a report of the maintainer, and other tvOS
  versions can differ.
- **`ratv-hap` keeps `NeedPin::submit_pin`.** It already takes any text. Its rustdoc says that
  the value can be the AirPlay password. Alternative: a second method `submit_password`.
  Rejected: the same code under two names.
- **AirPlay pairing keeps `POST /pair-pin-start`.** With the setting on, the device accepted it
  and the pair-setup start that followed. No evidence asks for another sequence.
- **`ratv_airplay::Error::PasswordLocked`,** mapped from `Status(453)` only when the requests of
  the connect carry the password answer, in the function that maps status 401 to
  `PasswordRejected`. Decided by the maintainer on 2026-12-30. So the three answers that can
  give `PasswordRejected` can give `PasswordLocked`. Status 453 with no password answer stays
  `Status(453)`: the public report names another cause for it on an old device.
  Alternative: a helper that is true for `Airplay(Status(453))`. Rejected: also true for a 453
  with another cause.
- **`Error::is_password_locked`,** only with the feature `mrp`, like the other two password
  helpers. `is_rejected` is true for the variant. `is_auth` is false: pairing again does not
  help. `is_transient` is false: the same call may work later, but the time is not known, and a
  host that tries again at once may keep the lock alive.
- **The rustdoc states only what was seen:** the device answered 453 after 7 wrong passwords in
  a row; the lock was gone about 12 minutes later, after the setting was turned off and on. It
  does not name a lock time.
- **Log lines:** `finish_with_password` logs `password accepted` at `debug` where `finish` logs
  `PIN accepted`. No line holds the password.
- **No ADR.** The change follows ADR 0015, 0036, 0039 and 0040 and makes no new durable rule.

Public API, additive:

```rust
// ratv::PinPrompt, ratv::companion::PinPrompt<S>, ratv::mrp::PinPrompt
impl PinPrompt {
    /// Completes pairing with the AirPlay password of the device as the
    /// secret. Use it when the device requires an AirPlay password: it shows
    /// no PIN then.
    pub async fn finish_with_password(self, password: &SecretString) -> Result<Credentials, Error>;
}

#[non_exhaustive]
pub enum Argument {
    // ...
    /// A pairing password that is empty.
    Password,
}

impl Error {
    /// True if the MRP connect failed because the device has locked the
    /// check of the AirPlay password.
    #[cfg(feature = "mrp")]
    pub const fn is_password_locked(&self) -> bool;
}

// ratv_airplay
#[non_exhaustive]
pub enum Error {
    // ...
    /// The device has locked the check of the AirPlay password.
    PasswordLocked,
}

// A host: the scan says which secret the user must give.
let prompt = ratv::pair(&endpoints, &PairOptions::default()).await?;
let credentials = if device.airplay_password_required() == Some(true) {
    prompt.finish_with_password(&password).await?
} else {
    prompt.finish(&pin).await?
};
```

The usage lines show the shape only.

Bounds: none new. `finish_with_password` uses the step timeout of `PairOptions::timeout` for
each step, as `finish` does. The password has no length limit in the library: it is hashed in
the SRP step and not sent.

## Risks / Trade-offs

Failure Mode Analysis:

- [The host calls `finish` with the password] → `InvalidArgument(Argument::Pin)` unless the
  password is only digits; the rustdoc of `finish` and of `is_valid_pin` names
  `finish_with_password`.
- [The host calls `finish_with_password` with a PIN while the device shows a PIN] → The pairing
  works: the secret is the same bytes. Only the typo guard is skipped.
- [Wrong password in pairing] → The device answers M3 with an error; the call fails with the
  device error and the prompt is used up. Whether the try counts toward the lock is not known;
  the rustdoc says so.
- [Empty password] → Refused before M3 is sent, so no try is used on the device.
- [The password in a log or in `Debug`] → The parameter is a `SecretString`; the prompt types
  do not keep it; a log test with `sensitive-logs` and trace logs checks that no line holds it.
- [The password stays in memory] → The library does not copy it. The SRP code clears its own
  secrets (`hap-pairing`, "Pairing secrets are cleared after use").
- [AirPlay pairing with the password fails on the device] → Task 3.1 runs it before the change
  is final. If it fails, `mrp::PinPrompt::finish_with_password` is not shipped (ADR 0019) and
  the artifacts are changed first.
- [Status 453 with another cause, for a connect with a password] → The caller sees
  `PasswordLocked` for it. Accepted: on our device 453 came only after wrong passwords, and
  the mapping needs a password challenge and an answer in the same connect.
- [The device answers 453 to the right password during the lock] → The host shows "locked",
  which is right. Not checked on the device.
- [A caller matched `Status(453)`] → It gets `PasswordLocked` for a connect with a password
  answer. The CHANGELOG names it. No release has shipped `Status(453)` for this case.
- [Public API] → Three additive methods, one additive `Argument` value, one additive variant
  and one additive helper.

## Migration Plan

Verification:

- Unit tests in `crates/ratv/src/error.rs` and `crates/ratv/src/lib.rs`: the helper, the text of
  `Argument::Password`, the empty check.
- Tests against the fake devices, which get a way to expect a password in place of the PIN:
  `crates/ratv/tests/companion.rs`, `crates/ratv/tests/mrp.rs` and `crates/ratv/tests/both.rs`
  for the scenarios of the spec deltas; `crates/ratv/tests/logs.rs` for the log rule.
- No fuzz target and no allocation test: no parser and no hot path changes.
- Feature sets: the default set and the CI feature loop.
- Test with a real Apple TV, with the approval of the maintainer for each run, with the probe
  `airplay_password_probe`, "Require Password" on: Companion pairing with the password; AirPlay
  pairing with the password; a Companion connect and an MRP connect with the new credentials.
  Each pairing adds one paired device on the Apple TV. The password comes from the environment
  and is never written to a file. `PasswordLocked` gets no new device run: the status 453 is in
  the results of 2026-12-30, and a new run locks AirPlay for a time (decided by the maintainer
  on 2026-12-30).

Rollback: the methods, the variant and the helper are additive. A caller that does not use them
gets the behavior of today, except that a connect with a password answer that gets status 453
fails with `PasswordLocked`.

## Open Questions

- Does AirPlay pairing work with the password as the secret? Task 3.1 answers it before the
  change is final.
- Do credentials from a Companion pairing with the password connect over Companion? Task 3.1
  answers it.

Both are answered by the device test. They do not block the start.

Answers from the device test, Apple TV 4K (AppleTV18,1), tvOS 27.3.1 (read on the device by the
maintainer after the run), 2026-12-30, "Require Password" on, one run of the probe mode `pair`:

- AirPlay pairing with the password as the secret worked. An MRP connect with these credentials
  and the password worked.
- Companion pairing with the password worked with `finish_with_password`. A Companion connect
  and an MRP connect (with the password) with these credentials worked.
- The device showed no PIN, no dialog and no message in both pairings.
