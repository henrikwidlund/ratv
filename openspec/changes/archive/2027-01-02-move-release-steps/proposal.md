# Proposal

## Why

The release steps are a section of `CONTRIBUTING.md`. Only maintainers do a release, so a
contributor does not need them, and they make the file longer. The maintainer wants
`CONTRIBUTING.md` to be about contributions only. The spec `release-and-licensing` and two ADRs
name `CONTRIBUTING.md` as the place of the steps, so the move needs a spec delta and a new ADR.

## What Changes

- The section "Release" of `CONTRIBUTING.md` moves to the new file `docs/release.md`, with the
  same text. `CONTRIBUTING.md` links to the new file.
- `release-and-licensing`, requirement "Publish with trusted publishing": the place of the setup
  for the first release becomes `docs/release.md`.
- A new ADR 0053 records the place and says how to read ADR 0031 and ADR 0035, which name
  CONTRIBUTING.
- The ADR index links to the new file.

Only the place of the text changes. No release step, no workflow, no behavior, no public API, no
protocol message and no tvOS version is affected. Not a breaking change. No new dependency.

## Capabilities

### New Capabilities

### Modified Capabilities

- `release-and-licensing`: one sentence, the file that describes the setup for the first release.

## Impact

- Code: none.
- Tests: none.
- Fuzz: none. No parser changes.
- Allocation tests: none.
- Docs: `docs/release.md` (new), `CONTRIBUTING.md`, `docs/adr/README.md`, ADR 0053 (new). No
  `CHANGELOG.md` entry: users of the library notice nothing.
