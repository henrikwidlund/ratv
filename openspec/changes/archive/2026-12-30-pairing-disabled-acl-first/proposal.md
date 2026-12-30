# Proposal

## Why

`Device::pairing_disabled` stays `Some(true)` for about 6 seconds after the user turns "Only
People Sharing This Home" off on the Apple TV. A host that scans in that time tells the user to
change a setting that is already changed.

The getter is true when the AirPlay TXT value `acl` or the Companion TXT value `rpFl` says so.
The device updates the two values at different times. Measured on an Apple TV 4K (AppleTV18,1),
tvOS 27.3.1, on 2026-12-30, 4 changes of the setting, with the time of each change known: `acl`
had the new value in a scan sent 1.5 seconds after the change. In the 2 changes that turned the
setting off, `rpFl` kept bit `0x04` until a scan sent about 6 seconds after the change.

## What Changes

- `Device::pairing_disabled` uses the AirPlay `acl` value alone when it is `0` or `1`. It reads
  bit `0x04` of the Companion `rpFl` value only when the device has no `acl` value in a known
  form.
- The rustdoc and the README name the measured delays.
- New example `txt_change_probe`, a test tool that measures the delay.

Not a breaking change of the API: the signature stays. The result differs only when the two
values do not agree: `acl` `0` with bit `0x04` of `rpFl` set gave `Some(true)` and gives
`Some(false)`.

Protocol messages: mDNS TXT records of `_airplay._tcp` (`acl`) and `_companion-link._tcp`
(`rpFl`). Checked with tvOS 27.3.1 on the device named above.

No new dependency.

## Capabilities

### New Capabilities

### Modified Capabilities

- `device-discovery`: `pairing_disabled` reads the Companion value only when the AirPlay value is
  not known.

## Impact

- Code: `crates/ratv-discovery/src/collector.rs` (the getter, its rustdoc and its unit test).
- Fuzz: `fuzz/fuzz_targets/dns.rs`, the expected value of the existing check `access`.
- Allocation tests: none. The getter does not allocate.
- Examples: `crates/ratv/examples/txt_change_probe.rs` and its entry in `crates/ratv/Cargo.toml`.
- Docs: `README.md` and `crates/ratv/README.md` (the same text), `CHANGELOG.md`.
