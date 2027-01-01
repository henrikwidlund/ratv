# Proposal

## Why

The specs use the word "scan" for two things: the mDNS scan that finds devices, and the speeds of
fast forward and rewind ("scan speed", "scan rates"). A reader can mix them up. The docs and the
code comments say "fast forward" and "rewind" since commits `bf45f11` and `5cf1cc3`; the specs
still have the second meaning in five titles and one sentence.

## What Changes

- `mrp-now-playing`: two scenario titles and one requirement title say "fast forward" in place of
  "scan".
- `playback-control`: one scenario title and one sentence.
- `merged-now-playing`: one scenario title.
- The four requirements that hold these scenarios get a new title. OpenSpec cannot change a
  scenario title in place, so each of them is removed and added with the same rules.

Only words change. No behavior, no public API, no protocol message and no tvOS version is
affected. Not a breaking change. No new dependency.

[ADR 0020](../../../docs/adr/0020-playback-follows-the-apps-command-list.md) keeps "scan rates"
and "scan speed": an accepted ADR is not edited. The terms list in `docs/ARCHITECTURE.md` says
that ADR 0020 uses these words.

## Capabilities

### New Capabilities

### Modified Capabilities

- `mrp-now-playing`: titles only. "Scan" becomes "fast forward" or "fast forward or rewind".
- `playback-control`: one title and one sentence, the same words.
- `merged-now-playing`: one title, the same words.

## Impact

- Code: the rustdoc of `set_playback_rate` in `crates/ratv/src/apple_tv.rs` and
  `crates/ratv/src/mrp.rs` has the same sentence as `playback-control` ("after a scan").
- Tests: none. No test names a changed title.
- Fuzz: none. No parser changes.
- Allocation tests: none.
- Docs: `docs/ARCHITECTURE.md` (the "Scan" entry of the terms list names the specs; after this
  change only ADR 0020 has the words). No `CHANGELOG.md` entry: users notice nothing.
