# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-29
- Reviewer: `@henrikwidlund`
- Change: fuzz-reach-follow-up

## In-Force ADR Context Reviewed

The ADRs in the list below were read. The other ADRs were not read in full for this change: it
touches fuzz targets, the spec and one test helper behind the feature `accessory` of `ratv-hap`,
and no dependency.

- docs/adr/0001-adopt-openspec.md - the change follows the OpenSpec workflow.
- docs/adr/0006-parsers-are-fuzzed.md - stays in force. No corpus, no seeds and no dictionary are added. "Targets check results" is kept: the built reads add checks of the values that the readers give.
- docs/adr/0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md - its first and third decision are followed: the four targets build the missing parts.
- docs/adr/0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md - the break checks of this change use its proof.

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change. ADR 0049 already holds the decision that a target builds what a short run does not find.

## Notes

- The `hap` target keeps the result of one pair-setup run for all inputs. This is a detail of one target and is recorded in design.md D2, not in an ADR.
