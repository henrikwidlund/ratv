# Proposal

## Why

The weekly fuzz job runs each target for 60 s with no stored corpus. In such a run five targets
reach the first parser, but not the code behind it, and the job still passes:

- `companion` decodes frames and messages. No message has the keys that the readers look for, so
  most readers of the answers and events never get a value.
- `archive` never gets an input that is a whole keyed archive. The readers of the text field data
  and of the Siri setting never get a member.
- `datastream` never gets a payload that is a valid binary plist. No MRP data is returned.
- `dns` parses records, but no record names a known service. The collector never has a service
  instance, so it builds no device and no follow-up query.
- `mrp` makes an app active in few inputs, never a player with an identifier, and never a kept
  message at the size limit. Inside the frame loop no app is active.

So a fault in this code does not show in the weekly run. ADR 0049 says how to fix it: the target
builds the parts of the input that a short run does not find.

## What Changes

- The `companion` target gets a flag bit. With it, the target builds one frame with a message
  from the input bytes: the keys of the message and of its content.
- The `archive` target reads each input one more way: the target builds the archive of the text
  field data and the archive of the Siri setting, and checks the values that the readers give.
- The `datastream` target gets a flag bit. With it, the target builds the plist of the payload
  around the input bytes, in the known layout and in other layouts.
- The `dns` target reads each input a second way: the target builds a response with records for
  the known services and their hosts.
- The `mrp` target reads each input a third way: the target builds a player path with an app and
  a player, adds a message at the size limit, and runs the frame checks on the state that this
  gives.
- Each target keeps the reads of the input that it has today.
- The reach of each new check is proved as ADR 0050 says (change `fuzz-break-check-runs`): 5 runs.

Not a breaking change. No change to the library code and no change to the fuzz workflow. Users
notice nothing, so no `CHANGELOG.md` entry.

Protocol messages: none are added or changed. The targets build Companion messages (the content
keys of the answers and events, `_tiD`, `_siriInfo`), the `sync` message of the AirPlay data
stream, mDNS responses and the MRP messages `SetNowPlayingPlayerMessage` and
`SetNowPlayingClientMessage`, in the forms that the library reads today. No test with a real
Apple TV: nothing on the wire changes.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `quality-gates`: the fuzz targets `companion`, `archive`, `datastream`, `dns` and `mrp` build
  the parts of their input that a short run does not find.

## Impact

- Fuzz crate: `fuzz/fuzz_targets/companion.rs`, `fuzz/fuzz_targets/archive.rs`,
  `fuzz/fuzz_targets/datastream.rs`, `fuzz/fuzz_targets/dns.rs`, `fuzz/fuzz_targets/mrp.rs`.
- Specs: `openspec/specs/quality-gates/spec.md` when the change is archived.
- Docs, CI, library code: none. The weekly run takes the same time.
- Depends on the change `fuzz-break-check-runs`: its rule is used for the break checks.
- Not in this change: `tlv8` and `txt`, which reach their parsers in full, the now playing
  archive and the MRP info dictionary of the `archive` target, and the code that no target calls
  (see design.md, "Non-Goals").
