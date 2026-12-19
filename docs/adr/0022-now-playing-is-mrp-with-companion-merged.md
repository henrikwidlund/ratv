# ADR 0022 — Now playing is MRP, with Companion merged in

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted                                               |
| **Supersedes** | — (none)                                               |
| **Date**       | 2026-12-19                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0014](0014-apple-tv-picks-the-protocol-per-call.md), [ADR 0024](0024-the-library-reports-facts-hosts-own-display-policy.md), [ADR 0025](0025-performance-first-allocations-are-measured.md), `merged-now-playing`, `mrp-now-playing`, `companion-now-playing`, [change](../../openspec/changes/archive/2026-12-19-now-playing/), [crates/ratv/README.md](../../crates/ratv/README.md), [docs/ARCHITECTURE.md](../ARCHITECTURE.md), PR #7, `fb76134`, `c084db9` |

## Context

Both protocols report what the device plays, but they differ:

- MRP has the most data: artist, album, languages, chapters, the play queue, the command list of
  the app and the details of the Apple TV app. The MRP value holds no image (it needs a separate
  request, and stored items drop the image data, see `strip` in `crates/ratv-mrp/src/player.rs`),
  and no subtitle flag.
- Companion sends less: title, state, rate, position, duration, the image, whether subtitles show,
  and the app (not all apps send it). It reports a state change about 0.5 s sooner than MRP
  (`crates/ratv/README.md`, "Now playing"; `docs/ARCHITECTURE.md`, "Now playing").

A caller of `AppleTv` wants one value, with the most data and the fastest state.

## Decision

`AppleTv::now_playing` uses the MRP value as the base. When both protocols name the same item
(the same title), Companion sets the state, rate and position if it changed them last, and gives
the image (`artwork_data`) and whether subtitles show (`captions_enabled`). With one protocol
open, the value is the data of that protocol alone. One merge task per handle with Companion does
this.

Reason: PR #7 (`fb76134`, "Merge Companion now playing into AppleTv::now_playing for faster state,
artwork and captions") names the three gains. The README records that Companion is about 0.5 s
sooner. `c084db9` keeps Companion-only data out of the MRP change tracking; the code comment in
`combine` (`crates/ratv/src/now_playing.rs`) says why: without an MRP value, the base is the
Companion data and must not count as an MRP change.

Alternatives considered:

- **MRP only.** Rejected (reconstructed): the state is about 0.5 s later, and there is no image
  without a separate request and no subtitle flag.
- **Companion only.** Rejected (reconstructed): most fields, the command list and the play queue
  are missing.
- **Let the caller merge.** Rejected (reconstructed): each host would write the same rules, and
  they need internal facts, such as which protocol changed a field last.

PR #7 has no description and `fb76134` has no body, so these reasons are the most likely ones,
based on the data that each protocol gives.

## Consequences

- The merge module needs the `companion` and `mrp` features, as `AppleTv` does. A handle with
  Companion runs the merge task also without MRP.
  The protocol clients keep their own `now_playing` receivers for callers of one protocol.
- The merge has its own rules; `merged-now-playing` states them (for the empty value after Home,
  see ADR 0024).
- Items are matched by title, so two items with the same title count as one item.
- The merge runs on each change of either protocol, so it is a hot path (see ADR 0025).
