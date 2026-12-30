# Proposal

## Why

When "Require Password" is on in the AirPlay settings of the Apple TV, MRP connects only with
`ClientOptions::airplay_password`. A host wants to know this before it connects, so it can ask
the user for the password first. Today it must read the raw TXT value itself
(`device.service(ServiceKind::AirPlay)?.txt.get("flags")`) and know which bit to test. The
library has no typed value for it.

## What Changes

- New getter `ratv_discovery::Device::airplay_password_required() -> Option<bool>`. It reads
  the AirPlay `flags` TXT value as one hex number and tests bit `0x80`.
- The `dns` fuzz target calls the getter, and checks its result for a `flags` value that the
  target builds.
- README and CHANGELOG name the getter.

Not a breaking change: one new method.

Protocol messages: the mDNS TXT record of `_airplay._tcp`, key `flags`. Checked with an Apple TV
4K (AppleTV18,1) with tvOS 27.3.1 on 2026-12-30, with a browse of the service: `flags=0x18644`
with the setting off, `flags=0x184c4` with the setting on. On the same device and day, with the
setting on, a connect with no password failed with `PasswordRequired`. Not checked: other
models and tvOS versions. bunatv (`PASSWORD_BIT = 0x80` in `src/core/utils/airplay-utils.ts`)
and pyatv (`PASSWORD_BIT = 0x80` in `pyatv/protocols/airplay/utils.py`) give bit `0x80` the same
meaning.

No new dependency.

## Capabilities

### New Capabilities

### Modified Capabilities

- `device-discovery`: a device says whether its AirPlay service asks for a password.
- `quality-gates`: the `dns` fuzz target calls the new getter.

## Impact

- Code: `crates/ratv-discovery/src/txt.rs` (parser of the `flags` value),
  `crates/ratv-discovery/src/collector.rs` (the getter).
- Tests: unit tests in `txt.rs` and `collector.rs`.
- Fuzz: `fuzz/fuzz_targets/dns.rs`.
- Docs: rustdoc, `crates/ratv/README.md`, `CHANGELOG.md`.
