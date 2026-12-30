# Design

## Context

See `proposal.md` for the reason. Current State Analysis at commit `2b17aa5`:

- `ratv_airplay::Error` has 10 variants (`crates/ratv-airplay/src/error.rs:4`) and is
  `#[non_exhaustive]`. `ratv_companion::Error` has 7 variants
  (`crates/ratv-companion/src/error.rs:4`) and is `#[non_exhaustive]`; `Device` holds the code,
  the domain and the message of an error answer.
- MRP connect: `airplay::verify` (`crates/ratv/src/airplay.rs:211`) sends pair-verify M1, checks
  the status of the answer with `ok` (`:228`, `rtsp::check` at
  `crates/ratv-airplay/src/rtsp.rs:455`) and gives the body to `handle_m2` (`:229`). An empty
  body has no state item, so `handle_m2` fails with `UnexpectedState { expected: 2, got: None }`.
- AirPlay pairing: `pair_inner` (`crates/ratv/src/mrp.rs:463`) sends `POST /pair-pin-start`
  (`:477`), reads its answer (`:478`), then sends pair-setup M1 (`:480`). `PairLink::receive`
  checks each status (`:587`), so status 403 for either request gives `Airplay(Status(403))`.
  The later steps (M3, M5) use the same `receive`.
- Companion pairing: `pairing::decode` (`crates/ratv-companion/src/pairing.rs:50`) fails with
  `InvalidField("_pd")` for every dictionary without `_pd` data. `decode_reply` (`:66`) wraps
  every error in `PairingReply` with the frame type, the length and the first 64 bytes. The
  caller (`crates/ratv/src/companion/io.rs:102`) puts the error into `Error::PairingStep`
  (`:119`).
- `Message::error` (`crates/ratv-companion/src/message.rs:147`) builds `Error::Device` from
  `_ec`, `_ed` and `_em` for request answers. Pairing replies do not use it.
- `Error::is_rejected` (`crates/ratv/src/error.rs:488`) is true for `Companion(Device)` at the
  top level and for `Airplay(Status(_))` and the three password errors. It does not look through
  `PairingStep`. The password helpers (`:511`, `:522`, `:534`) exist with the feature `mrp`.
  `root_cause` (`:311`) looks through `PairingStep`.
- One device error code has a name: `NO_HANDLER`, 58822
  (`crates/ratv/src/companion/client.rs:34`).
- The fuzz target `fuzz/fuzz_targets/companion.rs` checks that `decode_reply` and `decode` agree
  (`:351` to `:353`).
- `Device::pairing_disabled` (`crates/ratv-discovery/src/collector.rs`) reads the setting from a
  scan. The README names it (`crates/ratv/README.md:132`, `:224`, `:561`).
- Device facts, Apple TV 4K (AppleTV18,1), tvOS 27.3.1, 2026-12-30, "Allow Access" set to "Only
  People Sharing This Home", runs of `pairing_disabled_probe` started by the maintainer at 14:38
  and 14:57 UTC with the same results:
  - Companion connect with stored credentials: connected.
  - MRP connect with stored credentials: failed with
    `Hap(UnexpectedState { expected: 2, got: None })`.
  - One raw pair-verify M1 with a new key (run of 14:57 only): status 200, `Content-Length: 0`,
    no body.
  - Start of a Companion pairing: the reply to pair-setup M1 has frame type 4 and 40 bytes of
    OPACK, `e2 43 5f 65 63 31 88 e5 43 5f 65 6d 5b` and the text `Non-home access not allowed`.
    Read by hand: a dictionary with `_ec` (a 2-byte integer, 58760, which is -6776 as a signed
    16-bit value) and `_em` (the text). There is no `_ed`.
  - Start of an AirPlay pairing: `Airplay(Status(403))`.
  - The device showed no PIN, no dialog and no message.
  - With the setting set back, the Companion connect and the MRP connect worked.
- A first run at 14:37 UTC passed every step. Its cause was not found; the setting may not have
  been active yet.
- Public sources, read on 2026-12-30: bunatv reads only the TLV error item of a pairing reply and
  reports every status that is not 200 as a general pairing failure. pyatv sets pairing to
  "disabled" for the AirPlay TXT value `acl` `1`, turns every status 403 into a general
  authentication error, and reads `_em` only for request answers.
- Not checked: which of the two requests of the AirPlay pairing start gets status 403; the value
  of `_ec` with `ratv-codec`; whether "Require Password" was on (the device hides it while the
  setting is on); pairing and connects with "Anyone on the Same Network"; other models and tvOS
  versions; other causes for an empty pair-verify answer, for status 403 at the pairing start or
  for the code 58760.

## Goals / Non-Goals

**Goals:**

- A host can tell with one call that a pairing start or an MRP connect failed because the device
  allows access only to people who share its home.
- A Companion pairing reply that holds a device error shows the code and the message of the
  device.

**Non-Goals:**

- A check before the call. `Device::pairing_disabled` of a scan already gives it.
- A way to pair or to connect over MRP while the setting is on.
- A change to the Companion connect. It works with stored credentials while the setting is on.
- A try again or a wait after the error (ADR 0010).
- Names for other Companion error codes.
- `Error::is_rejected` for errors inside a pairing step. The living spec says that it does not
  look through pairing steps.

## Decisions

- **One helper, `Error::is_access_denied`,** over the errors of the protocol crates. Decided by
  the maintainer on 2026-12-30. It is the model of `is_password_locked`.
  Alternative: only variants, no helper. Rejected: a host must match two shapes, one inside
  `PairingStep`.
  Alternative: a new variant of `ratv::Error` in place of the protocol errors. Rejected: it
  loses the code, the message and the pairing step.
- **`ratv_airplay::Error::AccessDenied`** is the AirPlay form. The text is `the device allows
  access only to people who share its home`.
- **Status 403 maps to `AccessDenied` only at the AirPlay pairing start,** that is for the answer
  to `POST /pair-pin-start` and to pair-setup M1. Decided by the maintainer on 2026-12-30 as
  "status 403 at pair-setup M1"; the design covers both requests of the start because the run
  does not show which of them got the status (Open Questions). The mapping is in `pair_inner`,
  so M3 and M5 keep `Status(403)`.
  Alternative: map every status 403. Rejected: no device evidence for other requests.
- **An empty answer to pair-verify M1 maps to `AccessDenied`.** Decided by the maintainer on
  2026-12-30. The check is in `airplay::verify`, after the status check and before `handle_m2`:
  status 200 and a body of 0 bytes. A body that is not empty goes to `handle_m2` as today.
  Alternative: an own variant for the empty answer. Rejected: more API for the same fact.
  Alternative: the check in `ratv-hap`. Rejected: `ratv-hap` does not know the transport, and
  over Companion the device sends another reply.
- **`pairing::decode` returns `Error::Device` for a reply with `_ec` or `_em` and no `_pd`
  data.** The code is 0 when `_ec` is missing or not an integer, the domain and the message are
  empty when missing, as in `Message::error`. A reply with `_pd` data is pairing data, also when
  it has `_ec`.
- **`decode_reply` returns `Error::Device` as it is,** not inside `PairingReply`. The bytes of
  `PairingReply` help with a reply that could not be read; a device error is read in full. So
  the error text is `pair-setup M2: device error 58760: "Non-home access not allowed"`, and
  `root_cause` gives `Companion(Device { .. })`.
  Alternative: `PairingReply` with `Device` as its source. Rejected: the helper must look
  through a `Box`, and the text repeats the bytes of a message that is already decoded.
- **The helper matches the Companion code 58760 only as the cause of a pairing step.** A request
  answer with this code on an open connection was not seen. The code has a private constant in
  `crates/ratv/src/error.rs`. The helper does not match the message text: a text can change with
  the tvOS version or the language.
- **`is_rejected`** is true for `Airplay(AccessDenied)`, as for the status it replaces. It stays
  false for the Companion pairing step. `is_auth` and `is_transient` are false for both.
- **The helper exists with every feature set.** Each arm has the `cfg` of its protocol, as in
  `is_rejected`. Without `companion` and `mrp` it is always false.
- **The rustdoc states only what was seen:** the setting, the three failures, the device model
  and the tvOS version. It names `Device::pairing_disabled`.
- **No ADR.** The change follows ADR 0015, 0039 and 0040 and makes no new durable rule.

Public API, additive:

```rust
// ratv_airplay
#[non_exhaustive]
pub enum Error {
    // ...
    /// The device allows access only to people who share its home.
    AccessDenied,
}

impl ratv::Error {
    /// True if the device refused a pairing start or an MRP connect because
    /// "Allow Access" in its AirPlay settings is "Only People Sharing This
    /// Home". Pairing again does not help. The user must change the setting.
    #[must_use]
    pub const fn is_access_denied(&self) -> bool;
}

// A host:
match ratv::pair(&endpoints, &PairOptions::default()).await {
    Ok(prompt) => { /* ask for the PIN */ }
    Err(err) if err.is_access_denied() => { /* ask the user to change "Allow Access" */ }
    Err(err) => return Err(err),
}
```

The usage lines show the shape only.

Bounds: none new. The checks read answers that the existing size and time limits already cover.

## Risks / Trade-offs

Failure Mode Analysis:

- [An empty pair-verify answer with another cause] → The caller sees `AccessDenied` for it.
  Accepted: on our device the empty answer came only with the setting on, and before the change
  it was a state error that names no cause. The rustdoc names the evidence.
- [Status 403 at the pairing start with another cause] → The caller sees `AccessDenied` for it.
  Accepted for the same reason. The mapping covers only the two requests of the start.
- [The code 58760 with another cause in a pairing step] → `is_access_denied` is true for it.
  The error still holds the message of the device, so a log shows the real text.
- [A later tvOS version answers in another way] → The helper is false and the host sees the
  errors of today. `Device::pairing_disabled` of a scan still shows the setting.
- [A pairing reply with `_pd` data and `_ec`] → It is handled as pairing data, as today.
- [A pairing reply with `_ec` of a wrong type] → The code is 0 and the error is still `Device`
  when `_em` is a string; with no usable `_ec` and no usable `_em` the error stays
  `InvalidField("_pd")`.
- [A long `_em` from the device] → The frame size limit of the Companion connection bounds it.
  The message is copied once into the error.
- [The fuzz target] → Its check that `decode_reply` and `decode` agree is updated: both fail or
  both give the same data, and a `Device` error of `decode` is the error of `decode_reply`.
- [A caller matched the errors of today] → It gets the new errors. The CHANGELOG names the three
  cases.
- [Public API] → One additive variant and one additive helper. `decode` and `decode_reply` keep
  their signatures.

## Migration Plan

Verification:

- Unit tests in `crates/ratv-companion/src/pairing.rs`: the captured 40 bytes give
  `Device { code: 58760, domain: "", message: "Non-home access not allowed" }` from `decode` and
  from `decode_reply`; a reply with only `_em`; a reply with `_pd` and `_ec`; a reply with no
  `_pd`, no `_ec` and no `_em`. The first test also checks the value of `_ec` with `ratv-codec`.
- Unit tests in `crates/ratv/src/error.rs`: the helper for each scenario of the `error-model`
  delta, with each feature set of the CI loop.
- Tests against the fake devices: the fake Companion device answers pair-setup M1 with the
  captured bytes; the fake AirPlay device answers pair-verify M1 with status 200 and no body, and
  the pairing start with status 403. `crates/ratv/tests/companion.rs`, `crates/ratv/tests/mrp.rs`
  and `crates/ratv/tests/both.rs` cover the scenarios of the three spec deltas.
- Fuzz: `fuzz/fuzz_targets/companion.rs` builds and its check holds for the new result.
- No allocation test: no hot path changes.
- Feature sets: the default set and the CI feature loop.
- Test with a real Apple TV, with the approval of the maintainer for each run, with the probe
  `pairing_disabled_probe`, the setting on: `is_access_denied` is true for the MRP connect, the
  Companion pairing start and the AirPlay pairing start; with the setting back, both connects
  work. The probe also logs the status of each request of the AirPlay pairing start. No step
  sends a PIN, so no pairing is added.

Rollback: the variant and the helper are additive. A caller that does not use them sees other
errors than before for the three failures; revert the commit to get the old errors.

## Open Questions

- Which request of the AirPlay pairing start gets status 403, `POST /pair-pin-start` or
  pair-setup M1? The device test answers it. The mapping covers both, so the answer does not
  block the start. If only one of them gets it, the rustdoc names that one.

Answers from the device test, Apple TV 4K (AppleTV18,1), tvOS 27.3.1, 2026-12-30, "Allow Access"
set to "Only People Sharing This Home", one run of the probe `pairing_disabled_probe` with the
code of this change:

- Both requests of the AirPlay pairing start got status 403: `POST /pair-pin-start`, and
  pair-setup M1 sent after it on the same connection. The answer to M1 had no body.
- `is_access_denied` was true for the MRP connect (`Airplay(AccessDenied)`), for the Companion
  pairing start (pairing step `pair-setup M2` with the device error 58760) and for the AirPlay
  pairing start (`Airplay(AccessDenied)`).
- A raw pair-verify M1 got status 200 and an empty body again.
- The Companion connect with stored credentials worked. The device showed no PIN, no dialog and
  no message.
- With the setting set back, the Companion connect and the MRP connect worked.
