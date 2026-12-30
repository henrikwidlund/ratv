# Proposal

## Why

When "Allow Access" in the AirPlay settings of the Apple TV is "Only People Sharing This Home",
a client that is not part of the home of the user cannot pair. The library cannot be part of
that home: this needs the Apple account of the user. A host wants to know this before it starts
pairing, so it can tell the user to change the setting. Today it must read two raw TXT values
itself and know which value and which bit to test. The library has no typed value for it.

## What Changes

- New getter `ratv_discovery::Device::pairing_disabled() -> Option<bool>`. It reads the AirPlay
  TXT value `acl` and bit `0x04` of the Companion TXT value `rpFl`.
- The `dns` fuzz target calls the getter, and checks its result for `acl` and `rpFl` values
  that the target builds.
- README and CHANGELOG name the getter.
- A device probe (`pairing_disabled_probe`, a test tool) that shows what pairing and a connect
  with a stored key do while the setting is on.

Not a breaking change: one new method. No change to pairing or to a connect.

Protocol messages: the mDNS TXT records of `_airplay._tcp` (key `acl`) and of
`_companion-link._tcp` (key `rpFl`). Checked with an Apple TV 4K (AppleTV18,1) with tvOS 27.3.1
on 2026-12-30, with a browse of both services for each "Allow Access" setting:

| "Allow Access" | AirPlay `acl` | Companion `rpFl` |
|---|---|---|
| Everyone | `0` | `0x367A2` |
| Anyone on the Same Network | `0` | `0x36782` |
| Only People Sharing This Home | `1` | `0x367A6` |

Not checked: other models and tvOS versions. pyatv reads the same two values
(`acl == "1"` in `pyatv/protocols/airplay/utils.py`, `PAIRING_DISABLED_MASK = 0x04` in
`pyatv/protocols/companion/__init__.py`) and then reports that pairing is disabled. bunatv
does not read them.

No new dependency.

## Capabilities

### New Capabilities

### Modified Capabilities

- `device-discovery`: a device says whether its settings stop a new client from pairing.
- `quality-gates`: the `dns` fuzz target calls the new getter and checks its result.

## Impact

- Code: `crates/ratv-discovery/src/collector.rs` (the getter).
- Tests: unit tests in `collector.rs`.
- Fuzz: `fuzz/fuzz_targets/dns.rs`.
- Test tool: `crates/ratv/examples/pairing_disabled_probe.rs`, `crates/ratv/Cargo.toml`.
- Docs: rustdoc, `crates/ratv/README.md`, `CHANGELOG.md`.
