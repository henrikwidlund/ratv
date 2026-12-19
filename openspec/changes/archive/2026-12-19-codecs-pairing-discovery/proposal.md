# Proposal

## Why

The library already reads the Apple TV wire formats, pairs with a PIN and finds devices with mDNS,
but this behavior is written down only in code, docs and commit messages. This backfill records
it as living specs and the decisions behind it as ADRs, and adds no code.

## What Changes

- New spec `wire-codecs`: TLV8 with fragments, OPACK encode and decode with references, binary
  plist decode with its limits, keyed archive UIDs, and the rule that no input makes a decoder
  panic.
- New spec `hap-pairing`: `pair` and `PinPrompt::finish` over Companion or AirPlay, the input
  checks, pairing errors, the credentials text format, pair-verify, the session cipher and
  transient pair-setup. The `accessory` feature is in `build-features-and-platforms`.
- New spec `device-discovery`: `scan` and `scan_until`, the query and end rules, IPv6, the address
  rules, the `Collector` limits and the `Device` helpers.
- New ADRs 0002 to 0006.

## Capabilities

### New Capabilities

- `wire-codecs`: read and write TLV8, OPACK and binary plist, with bounded work for device data.
- `hap-pairing`: pair one time with the PIN that the TV shows, and verify each connection with
  stored credentials.
- `device-discovery`: find Apple TV devices with mDNS.

### Modified Capabilities

None.

## Impact

None: documentation only. No code, API or dependency changes.

Protocol messages the specs describe: HAP pair-setup M1 to M6 and pair-verify M1 to M4 in TLV8,
carried in Companion pairing frames (OPACK `_pd`) or in AirPlay `POST /pair-setup`, `/pair-verify`
and `/pair-pin-start`; mDNS PTR, SRV, TXT, A and AAAA records. The README "Tested" section names the
devices and tvOS versions the library was used with (tvOS 26.6.1, 27.2.1 and 27.3).
