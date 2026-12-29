# Proposal

## Why

A change that adds a fuzz check proves that the weekly run reaches it: with a temporary panic at
the check, one 60 s run with no stored corpus must fail in its first 10 s. The time to the panic
changes much from run to run. For the `bplist` target, 15 runs with the same code took from 1.3 s
to 15.4 s, and 14 of them were below 10 s. So one run proves little: a fast run can hide a check
that is reached late in most runs, and a slow run can fail a check that is reached in time in
almost every run.

## What Changes

- The proof of the reach of a new fuzz check needs 5 runs with the panic, each with a new, empty
  folder for the inputs. Each run must fail with the panic in its 60 s. At least 4 of the 5 must
  fail in their first 10 s.
- ADR 0050 records this decision. It supersedes the part of ADR 0049 that asks for one run.
- `CONTRIBUTING.md` step 5 names the 5 runs.

Not a breaking change. No change to the library code, to a fuzz target or to the fuzz workflow.
Users notice nothing, so no `CHANGELOG.md` entry.

Protocol messages: none. No test with a real Apple TV: nothing on the wire changes.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `quality-gates`: the requirement "The reach of a new fuzz check is proved" asks for 5 runs, of
  which at least 4 fail in their first 10 s.

## Impact

- Docs: `CONTRIBUTING.md` step 5. New `docs/adr/0050-*.md` and two lines in `docs/adr/README.md`.
- Specs: `openspec/specs/quality-gates/spec.md` when the change is archived.
- Code, fuzz crate, CI: none.
- The checks that are already committed are not proved again. The rule holds for changes after
  this one.
