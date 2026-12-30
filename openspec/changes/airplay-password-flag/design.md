# Design

## Context

Current State Analysis at commit `164fee3`.

- `crates/ratv-discovery/src/collector.rs`: `Device` has 7 public getters that read TXT values
  (`:171` to `:235`). `airplay_features` (`:232`) is the only one that parses a value; it uses
  `parse_features` (`crates/ratv-discovery/src/txt.rs:62`). No getter reads the key `flags`.
- `parse_features` takes `0xLOW` or `0xLOW,0xHIGH` with 32 bits for each part. It does not fit a
  `flags` value: it accepts a second part, and it accepts a sign (`u32::from_str_radix` takes
  `+`).
- `fuzz/fuzz_targets/dns.rs`: `TXT_KEYS` (`:50`) lists the 9 keys that `Device` reads. The
  target builds TXT entries from it (`:155` to `:185`) and calls the getters (`:291` to `:295`).
  The call of `airplay_features` has no check of the result.
- `crates/ratv/README.md:227` to `:254` describes the connect with a password. It does not say
  how to know before the connect that a password is needed.

Device evidence (maintainer, 2026-12-30, AppleTV18,1, tvOS 27.3.1, a browse of `_airplay._tcp`
and `_raop._tcp`):

| "Require Password" | `_airplay._tcp` `flags` | `_raop._tcp` `sf` | `pw` key |
|---|---|---|---|
| off | `0x18644` | not noted | none |
| on | `0x184c4` | `0x184c4` | none |

The values differ in two bits: `0x80` is set and `0x200` is cleared with the setting on. bunatv
and pyatv both name `0x80` the password bit and `0x200` the legacy pairing bit. Why the device
clears `0x200` is not checked.

On the same day and device, with the setting on: a connect without a password failed with
`Error::Airplay(PasswordRequired)` on each try, and a connect with the right password opened.

## Goals / Non-Goals

**Goals:**

- A host can ask a found `Device` whether MRP over AirPlay needs a password, without knowledge
  of TXT keys or bits.

**Non-Goals:**

- Getters for other bits of `flags` (`0x8`, `0x200`).
- A read of RAOP `sf` or of the key `pw`. bunatv and pyatv read them, but `pw` was not seen on
  the device, and the library connects only over `_airplay._tcp` (decision of the maintainer,
  2026-12-30).
- A change to the connect: the error `PasswordRequired` still decides.
- The 401 answer in pairing.

## Decisions

### D1: `Option<bool>` on `Device`

```rust
impl Device {
    /// True when the AirPlay service asks for a password ...
    #[must_use]
    pub fn airplay_password_required(&self) -> Option<bool>;
}
```

Usage:

```rust
if device.airplay_password_required() == Some(true) {
    // Ask the user for the password, then set `ClientOptions::airplay_password`.
}
```

`None` means "not known": no AirPlay service, no `flags` value, or a value that is not hex. A
host can then connect and handle `Error::is_password_required` as today.

Alternatives:

- `bool` with false for "not known": a host could not tell "no password" from "no data", for
  example in a scan that did not get the TXT record.
- A typed `AirPlayFlags` value with all bits: only one bit has device evidence and a user.

Not a breaking change.

### D2: A parser for one hex number

`txt::parse_flags(s: &str) -> Option<u64>`, private to the crate: an optional `0x` or `0X`, then
one or more hex digits and nothing else. The getter tests bit `0x80` of the result.

64 bits, because the size of the value is not specified; the values seen need 17 bits. A value
that does not fit gives `None`.

The parser does not allocate.

### D3: The `dns` fuzz target builds a `flags` value and checks the result

- `TXT_KEYS` gets `flags`, and the loop over the found devices calls the getter, as it calls
  `airplay_features`.
- A third read of the input, `flags`, builds a response of its own (ADR 0049): a SRV record and
  a TXT record of one AirPlay instance, where the TXT record has the one entry `flags=` and a
  value. The input gives a form byte and 8 bytes for a number. The value is the number in hex,
  in lower or upper case, with nothing, `0x` or `0X` before it. The collector gets the
  response, and the target checks that the getter of the one device gives bit `0x80` of the
  number. This does not use the code of the parser.
- With bit 7 of the form byte the value is a field of the input as it is, and the result is not
  checked. This keeps the values that are not hex in reach.

Break checks (ADR 0050, the command of `CONTRIBUTING.md` step 5), a temporary `panic!` at each
place, 5 runs each: (a) after the check, where the getter gave true; (b) the same, where it
gave false.

Alternatives:

- Only a call with no check, as for `airplay_features`. Rejected: ADR 0006 asks that targets
  check results.
- A `flags` entry in the built read (`built`) and a check in the loop over the found devices.
  Tried and rejected: the device needs a SRV record and a TXT record of the same AirPlay
  instance, which the fuzzer finds too late. Measured on 2026-12-30 on macOS, 5 runs for each
  place: 3 of 5 and 2 of 5 runs failed in their first 10 s, so the proof of ADR 0050 did not
  hold.

## Risks / Trade-offs

Failure Mode Analysis (the change adds a parser of a value from the network and a public
method):

- [A `flags` value that is long, empty or not hex] → `None`; no panic, no allocation. The fuzz
  target and the unit tests cover it.
- [Another model or tvOS version uses bit `0x80` in another way] → Not checked. The rustdoc and
  the README say that the connect error decides. bunatv and pyatv
  use the same bit for all devices.
- [The TXT record seen is old: the user changed the setting after the scan] → Same answer: the
  connect error decides.
- [The device sets the key `pw` and not the bit] → Not seen on tvOS 27.3.1. The getter gives
  false then, and the connect fails with `PasswordRequired` as today.

Bounds: the change adds no queue, buffer or wait.

## Migration Plan

Verification target: unit tests in `ratv-discovery` (`cargo test --locked -p ratv-discovery`),
the `dns` fuzz target with the break checks of D3 and one 60 s run with a new, empty folder that
must pass, and the full check set of CONTRIBUTING.md before the commit. Feature sets:
`ratv-discovery` has none; `ratv` exports `Device` with the feature `discovery`.

No test with a real Apple TV: the change does not alter what the library sends, and the two
`flags` values of the unit test are from the device.

Archive the change after it is on `main`.

## Open Questions

None that block the work.
