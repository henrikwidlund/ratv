# Proposal

## Why

Some AirPlay speakers are missing from the result of a scan, so a client cannot offer them as
audio outputs. A speaker that publishes AirPlay `pi` but no `psi` has no output UID. And while one
device has incomplete records, the scan no longer asks for devices whose first answer was lost.

## What Changes

- `Device::output_uid` gives AirPlay `pi` when there is no `psi`.
- A round each second sends the first query also while records are missing, and then the queries
  for the missing records.
- The early round after an answer of a direct target asks only for the missing records. When the
  answer names no service, it sends nothing, and the first query goes out again with the next
  round of the 1 s interval.

Not a breaking change: no signature changes.

Protocol messages: mDNS queries and the AirPlay TXT record. No tvOS version dependency.

No new dependencies.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `device-discovery`: modified requirements "Queries are sent again each second", "A scan of
  direct targets ends when every target answered" and "Device helpers".

## Impact

- Code: `crates/ratv-discovery/src/collector.rs`, `crates/ratv/src/discovery.rs` and their tests.
- `CHANGELOG.md`.
- Clients: the audio output list of `uc-intg-appletv` can show more speakers.
