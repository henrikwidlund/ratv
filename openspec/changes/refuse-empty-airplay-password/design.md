# Design

## Context

See `proposal.md` for the reason. Current State Analysis at commit `2ddabad`:

- `ClientOptions::check` (`crates/ratv/src/options.rs:133`) refuses a time limit of zero. It is
  the first statement of every connect call: `companion::Client::connect` and `connect_stream`
  (`crates/ratv/src/companion/client.rs:1339`, `:1369`), `mrp::Client::connect`
  (`crates/ratv/src/mrp.rs:883`), `AppleTv::connect` and `connect_missing`
  (`crates/ratv/src/apple_tv.rs:519`, `:640`).
- The MRP connect answers a password challenge with the option as it is
  (`crates/ratv/src/airplay.rs:205`), also with an empty text.
- `check_password` (`crates/ratv/src/lib.rs:155`) refuses an empty pairing password with
  `Argument::Password`.
- Device fact, Apple TV 4K, tvOS 27.3.1: the check of the AirPlay password was locked after 7
  connects in a row with a wrong password (`crates/ratv/README.md`).
- Not checked: whether tvOS lets a user set an empty AirPlay password.

## Goals / Non-Goals

**Goals:**

- An empty AirPlay password in the options never reaches the device.
- One rule for the pairing password and the connect password.

**Non-Goals:**

- A change to the sans-IO crate `ratv-airplay`: `Session::set_password` hashes every text.
- A check of other forms of the password (length, characters).

## Decisions

- **`ClientOptions::check` calls `check_password`.** The check sits where the time limits are
  checked, so all five connect calls get it and nothing is sent. Alternative: check only in the
  MRP connect. Rejected: `AppleTv::connect` would connect Companion first and then fail MRP, and
  a host would see the error only in `connect_error`.
- **A Companion-only connect fails too.** Companion does not use the password, but the options
  are not valid, and one rule for every connect call is easier to explain. This is the rule of
  the time limits: `stall_timeout` of zero fails every connect.
- **The error is `Argument::Password`,** the argument of the empty pairing password. A host that
  handles it for pairing handles it for the connect.
- **The time limits are checked first.** A zero time limit and an empty password give the
  argument of the time limit.
- **No ADR.** The change makes no new durable rule.

Public API, the field stays:

```rust
pub struct ClientOptions {
    /// AirPlay password of the device. `None` by default.
    pub airplay_password: Option<SecretString>,
    // ...
}
```

```rust
let mut options = ClientOptions::default();
options.airplay_password = Some(SecretString::from(""));
// Err(Error::InvalidArgument(Argument::Password)), nothing is sent.
let result = mrp::Client::connect(addr, &credentials, &options).await;
```

Not a breaking change of the API. One changed result: a connect with an empty password fails
before it sends.

Bounds: none new.

## Risks / Trade-offs

Failure Mode Analysis:

- [A device with an empty AirPlay password cannot connect] → Not known to exist. A report with
  device data would start a new change.
- [A host sets `Some("")` on purpose for "no password"] → The connect fails at once with a clear
  argument, and the docs of the option name the rule.

## Migration Plan

No migration. Verification target: the unit test of `ClientOptions::check` and the tests against
the fake devices for each connect call, built with all features and with each feature set of
the project context. No test with a real Apple TV: nothing is sent.

## Open Questions

None.
