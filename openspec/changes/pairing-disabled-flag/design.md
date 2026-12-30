# Design

## Context

Current State Analysis at commit `9f9202e`.

- `crates/ratv-discovery/src/collector.rs`: `Device` has 8 public getters that read TXT values
  (`:171` to `:249`), through the private `txt` (`:165`). `airplay_password_required` (`:245`)
  reads AirPlay `flags` with `parse_flags` (`crates/ratv-discovery/src/txt.rs:82`). No getter
  reads the keys `acl` and `rpFl`.
- `Txt::get` compares keys without case (`crates/ratv-discovery/src/txt.rs:35`), so `rpFl` and
  `rpfl` are the same key.
- `fuzz/fuzz_targets/dns.rs`: `TXT_KEYS` (`:51`) lists the 10 keys that `Device` reads. The loop
  over the found devices calls the getters (`:293` to `:297`). The read `flags` (`:333`) builds a response
  for one AirPlay instance and checks `airplay_password_required`.
- `crates/ratv/README.md:118` to `:133` lists the settings of the Apple TV that matter. It does
  not name "Allow Access".

Device evidence (maintainer, 2026-12-30, AppleTV18,1, tvOS 27.3.1, a browse of `_airplay._tcp`
and `_companion-link._tcp` for each setting, "Require Password" off):

| "Allow Access" | AirPlay `acl` | Companion `rpFl` | AirPlay `flags` |
|---|---|---|---|
| Everyone | `0` | `0x367A2` | `0x18644` |
| Anyone on the Same Network | `0` | `0x36782` | `0x18644` |
| Only People Sharing This Home | `1` | `0x367A6` | `0x18644` |
| Everyone (set again) | `0` | `0x367A2` | `0x18644` |

`rpFl` bit `0x04` is set only with "Only People Sharing This Home". Bit `0x20` is set with
"Everyone" and with "Only People Sharing This Home", and clear with "Anyone on the Same
Network"; what it means is not known.

pyatv gives both values the same meaning: `acl == "1"` and `rpfl & 0x04` each make its pairing
state `Disabled`. bunatv has no code for them; a comment in its types says that `acl` is
"usually 0 or 2". The value `2` was not seen on our device.

## Goals / Non-Goals

**Goals:**

- A host can ask a found `Device` whether the settings of the device stop a new client from
  pairing, without knowledge of TXT keys or bits.

**Non-Goals:**

- Pairing while the setting is on. It needs the Apple account of the user.
- A getter that tells "Everyone" from "Anyone on the Same Network". Only `rpFl` bit `0x20`
  differs, and its meaning is not known.
- A change to pairing or to a connect, or a new error. `pair` takes addresses and no `Device`.
  What the device answers to pairing while the setting is on is checked with the probe of
  D4; a typed error for it would be a change of its own.
- A read of `acl` or `rpFl` of another service.

## Decisions

### D1: One getter with `Option<bool>` on `Device`

```rust
impl Device {
    /// True when the settings of the device stop a new client from pairing ...
    #[must_use]
    pub fn pairing_disabled(&self) -> Option<bool>;
}
```

Usage:

```rust
if device.pairing_disabled() == Some(true) {
    // Tell the user to change "Allow Access" in the AirPlay settings of the TV.
}
```

The two sources:

- AirPlay `acl`: the text `1` is true, the text `0` is false, each other text is no value.
- Companion `rpFl`: `parse_flags` gives the number; bit `0x04` set is true, clear is false. A
  text that `parse_flags` does not take is no value.

The result is true when one source is true, `None` when both give no value, and else false.
One setting of the device changes both values, so a host needs one answer. True wins when the
two do not agree: the TXT record of one service can be older than the one of the other.

`None` means "not known". A host can then start pairing as today.

Alternatives:

- One getter for each service (decision of the maintainer, 2026-12-30: one getter). A host
  would have to combine them, and the setting changes both.
- `acl` as a number, with each value that is not 0 as true. Rejected: only `0` and `1` have
  device evidence (ADR 0039).
- A typed value for the three settings. Rejected: see the Non-Goals.

Not a breaking change.

### D2: No new parser

`rpFl` is read with `txt::parse_flags`, which takes one hex number of at most 64 bits with or
without `0x`. Its doc comment names both users. `acl` is compared with two texts. The getter
does not allocate.

### D3: The `dns` fuzz target builds both values and checks the result

- `TXT_KEYS` gets `acl` and `rpFl`, and the loop over the found devices calls the getter.
- A fourth read of the input, `access`, builds a response of its own (ADR 0049): a SRV record
  and a TXT record for one AirPlay instance and for one Companion instance, all with the same
  host, so the collector gives one device. The input gives a form byte and 8 bytes for a number.
  - Bits 0 to 1 of the form byte pick the AirPlay entry: `x=`, `acl=0`, `acl=1` or `acl=2`.
  - Bits 2 to 3 pick the Companion entry: `x=`, or `rpFl=` with nothing, `0x` or `0X` before
    the number in hex. Bit 6 makes the hex digits upper case.
  - The target checks the result of the getter against the two picks and bit `0x04` of the
    number. This does not use the code of the getter or of the parser.
  - With bit 7 the `rpFl` value is a field of the input as it is, and the result is not
    checked. This keeps the values that are not hex in reach.

Break checks (ADR 0050, the command of `CONTRIBUTING.md`), a temporary `panic!` at each place,
5 runs each: after the check, where the getter gave (a) true, (b) false, (c) no value.

Alternative: only a call with no check. Rejected: ADR 0006 asks that targets check results.

### D4: A device probe shows what the device does while the setting is on

`crates/ratv/examples/pairing_disabled_probe.rs`, a test tool. The maintainer sets "Only People
Sharing This Home" and starts it. It makes, each on a key press and with its time logged: one
Companion connect and one MRP connect with a stored key, the start of a Companion pairing, and
the start of an AirPlay pairing. It never sends a PIN or a password, so it adds no pairing.
Then the maintainer sets "Allow Access" back, and the probe connects one more time.

The result decides the wording of the rustdoc and the README: they state only what the run
showed.

## Risks / Trade-offs

Failure Mode Analysis (the change adds a read of two values from the network and a public
method):

- [An `acl` or `rpFl` value that is long, empty or not of the known form] → no value from that
  source; no panic, no allocation. The fuzz target and the unit tests cover it.
- [Another model or tvOS version uses `acl` or bit `0x04` in another way] → Not checked. The
  rustdoc says that the value is a hint from the scan and that the result of pairing decides.
  pyatv uses the same two values for all devices.
- [The TXT record seen is old: the user changed the setting after the scan] → Same answer: the
  result of pairing decides.
- [`acl` is `2` on some device, as the comment in bunatv says] → no value from AirPlay; the
  Companion bit still answers.

Bounds: the change adds no queue, buffer or wait.

## Migration Plan

Verification target: unit tests in `ratv-discovery` (`cargo test --locked -p ratv-discovery`),
the `dns` fuzz target with the break checks of D3 and one 60 s run with a new, empty folder that
must pass, and the full check set of CONTRIBUTING.md before the commit. Feature sets:
`ratv-discovery` has none; `ratv` exports `Device` with the feature `discovery`.

Test with a real Apple TV: the browse above gives the values of the unit tests. The probe of D4
is run one time by the maintainer; the change does not alter what the library sends.

Archive the change after it is on `main`.

## Open Questions

None that block the work.

Answered by the probe of D4 (maintainer, 2026-12-30, AppleTV18,1, tvOS 27.3.1, "Only People
Sharing This Home" on, a key from a Companion pairing of the same day). The Apple TV showed no
PIN, dialog or message in any step. The probe had an AirPlay password in its options. The state
of "Require Password" in the run was not checked: the browse 15 minutes before gave `flags`
`0x18644` (off) for each setting, and the maintainer reports that the Apple TV hides "Require
Password" while "Only People Sharing This Home" is on. The setting was set back to "Everyone".

| Step | Result |
|---|---|
| Companion connect with the stored key | connected |
| MRP connect with the stored key | failed: `Hap(UnexpectedState { expected: 2, got: None })` |
| Start of a Companion pairing | failed at pair-setup M2: the reply has no `_pd`; it holds an error code and the text "Non-home access not allowed". `Error::is_rejected` is false |
| Start of an AirPlay pairing | failed: `Airplay(Status(403))`. `Error::is_rejected` is true |
| Both connects after the setting was set back | connected |

Left for a change of its own, if the maintainer wants it: a typed error for these three
failures.
