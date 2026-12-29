# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-29
- Reviewer: `@henrikwidlund`
- Change: fuzz-reach-more-targets

## In-Force ADR Context Reviewed

The ADRs in the list below were read. ADR 0002, 0005, 0026, 0027 and 0028 also name fuzzing (text
search of `docs/adr/`). They and the other ADRs were not read in full for this change: it touches
only fuzz targets and the spec, no library code and no dependency.

- docs/adr/0001-adopt-openspec.md - the change follows the OpenSpec workflow.
- docs/adr/0006-parsers-are-fuzzed.md - stays in force. "No corpus is stored" is kept: the change adds no corpus, no seeds and no dictionary. "Targets check results" is kept: the built reads use the checks that the targets have, and add checks of the cut form of a kept MRP message and of the values that the readers give for a built archive. The gap that this ADR names (the `dns` target and the AirPlay `features` value) is closed in the living spec ("The dns fuzz target reads every TXT value"); the built response of this change brings a `features` value into reach of a short run.
- docs/adr/0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md - the time limit of the weekly fuzz job does not change: each target still runs 60 s.
- docs/adr/0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md - its first and third decision are followed: the five targets build the missing parts, with no dictionary and no seeds. Its consequence names `companion`, `datastream` and `dns` as targets that reach little; this change fixes them, `archive` and `mrp`.
- docs/adr/0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md - the break checks of this change use its proof. This ADR comes with the change `fuzz-break-check-runs`, which must be approved first.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change. ADR 0049 already holds the decision that a target builds what a short run does not find.

## Notes

- ADR 0030 is superseded by ADR 0034 and was not used.
- ADR 0049 also names `tlv8` and `txt` as targets that reach little. Measured on 2026-12-29, their parsers are reached in full, so they are not part of this change.
