# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-29
- Reviewer: `@henrikwidlund`
- Change: fuzz-break-check-runs

## In-Force ADR Context Reviewed

The ADRs in the list below were read. ADR 0002, 0005, 0026, 0027 and 0028 also name fuzzing (text
search of `docs/adr/`). They and the other ADRs were not read in full for this change: it touches
only docs and the spec, no code and no dependency.

- docs/adr/0001-adopt-openspec.md - the change follows the OpenSpec workflow.
- docs/adr/0006-parsers-are-fuzzed.md - stays in force. The weekly run keeps its 60 s, and no corpus is stored.
- docs/adr/0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md - the time limit of the weekly fuzz job does not change: the proof is made by a developer, not in CI.
- docs/adr/0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md - its second decision (one run proves the reach) is replaced. Its first decision (a target builds the missing parts) and its third (no dictionary, no seeds) stay in force.

## Repository-Level ADRs Created

- docs/adr/0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md - the reach of a new fuzz check is proved with 5 runs of 60 s with no stored corpus: each fails with the temporary panic, at least 4 in their first 10 s.

## Notes

- ADR 0050 supersedes only part of ADR 0049. The file of ADR 0049 is not changed; its line in the index of `docs/adr/README.md` names ADR 0050.
- ADR 0030 is superseded by ADR 0034 and was not used.
