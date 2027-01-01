# Design

## Context

See `proposal.md` for the reason. Current State Analysis at commit `97020ca`:

- `openspec/specs/mrp-now-playing/spec.md`: scenario "Playing at a scan speed" (line 106),
  scenario "Scan rates only" (line 322), requirement "Normal speed or scan speed" (line 340).
- `openspec/specs/playback-control/spec.md`: the sentence "A caller should use `play` to get back
  to normal speed after a scan." (line 231) and scenario "Scan rates only" (line 233).
- `openspec/specs/merged-now-playing/spec.md`: scenario "Scan speed from Companion" (line 58).
- No file outside `openspec/specs/` and the archived changes names one of these titles.
- `docs/ARCHITECTURE.md`, "Terms": the entry "Scan" says that some specs and ADR 0020 use "scan
  speed" and "scan rates".

No public API changes, so there are no Rust signatures to show.

## Goals / Non-Goals

**Goals:**

- In the living specs, "scan" means the mDNS scan only.

**Non-Goals:**

- A change to ADR 0020 or to an archived change.
- A change to code, tests or behavior.

## Decisions

1. **The word is "fast forward" for a rate above normal speed, and "fast forward and rewind"
   where negative rates are meant too.** The scenarios with the rates 4.0, 8.0 and 24.0 have
   positive rates only, so their titles say "fast forward". The requirement on
   `is_playback_speed` covers every rate that is not a normal speed, so its title says
   "Normal speed, or fast forward or rewind speed".
   Alternative: keep "scan" and explain it in the terms list only. Rejected by the maintainer:
   one word would keep two meanings in the specs.
2. **A requirement with a changed scenario title is removed and added under a new title.**
   OpenSpec 2.4.1 refuses a `MODIFIED` block that leaves out a scenario name of the living
   spec, and it refuses a requirement that is in `ADDED` and in `REMOVED`. So the four
   requirements get a new title: "The state depends on the rate", "The normal playback speeds"
   (`mrp-now-playing`), "Only a listed playback rate is sent" (`playback-control`) and "The
   merged rate follows the merged state" (`merged-now-playing`). The `ADDED` blocks hold the
   full requirement, word for word except the changed words. The requirement on
   `is_playback_speed` has no scenario with "scan", so `RENAMED` is enough for it.
   Alternative: edit the scenario titles in `openspec/specs/` by hand. Rejected: the living
   specs change only when a change is archived.

Bounds: none are added. Failure Mode Analysis: not needed, no risky surface is touched.

## Risks / Trade-offs

- A link or a note that names an old title no longer matches. Checked: none outside the archived
  changes, also for the four requirement titles that change.
- The archive puts an added requirement at the end of its spec, so the four requirements move
  within their files.

## Migration Plan

None. Verification: the OpenSpec validate commands, and a search for "scan speed" and "scan
rate" in `openspec/specs/` with no match.

## Open Questions

None.
