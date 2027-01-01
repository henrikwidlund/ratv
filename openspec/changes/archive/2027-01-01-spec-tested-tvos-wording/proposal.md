# Proposal

## Why

The spec `hap-pairing` says that credentials from Companion pairing work for MRP "on recent tvOS
versions". A reader cannot tell which versions are meant. The README says "the tested tvOS
versions" and lists these versions. `CHANGELOG.md` and the rustdoc say the same since commit
`036ffcc`.

## What Changes

- `hap-pairing`, requirement "Pairing picks the protocol from the endpoints": "on recent tvOS
  versions" becomes "on the tested tvOS versions".

Only words change. No behavior, no public API, no protocol message and no tvOS version is
affected. Not a breaking change. No new dependency.

## Capabilities

### New Capabilities

### Modified Capabilities

- `hap-pairing`: one sentence, the words for the tvOS versions.

## Impact

- Code: none.
- Tests: none.
- Fuzz: none. No parser changes.
- Allocation tests: none.
- Docs: none. No `CHANGELOG.md` entry: users notice nothing.
