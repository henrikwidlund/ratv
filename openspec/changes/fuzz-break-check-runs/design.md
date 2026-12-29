# Design

## Context

Current State Analysis at commit `2634dc5`. The rule for the proof of reach is in three places:

- `docs/adr/0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md:46` to `:49`: one 60 s
  run with no stored corpus must fail with the panic in its first 10 s.
- `openspec/specs/quality-gates/spec.md:327` to `:339`: the requirement "The reach of a new fuzz
  check is proved" with 2 scenarios.
- `CONTRIBUTING.md:87` to `:96`: step 5, with the two commands.

No script and no CI job makes the proof. A developer makes it by hand and removes the panic.

Measured on macOS on 2026-12-29 for the `bplist` target: 15 runs with the same code, 1.3 s to
15.4 s to the panic, median 2.3 s, 14 runs below 10 s. The archived change `fuzz-reach`
(design.md D2) has the median, the count below 10 s and the slowest run.
A run starts from a random seed when no `-seed=` option is given. Not
measured: the same runs on Linux, where the weekly job runs.

See proposal.md, "Why".

## Goals / Non-Goals

**Goals:**
- One slow run does not fail the proof, and one fast run does not pass it.
- The rule reads the same in the ADR, the spec and `CONTRIBUTING.md`.

**Non-Goals:**
- A script or a CI job that makes the 5 runs.
- A new proof for the checks that are already committed.
- A change to the 60 s and the 10 s, to the fuzz workflow or to a fuzz target.
- A proof on Linux.

## Decisions

### D1: 5 runs, each fails, at least 4 in their first 10 s

Decided by the maintainer on 2026-12-29.

- Each run has a new, empty folder for the inputs. A folder of an earlier run holds inputs that
  are close to the check, so the next run is faster.
- Each run uses the options of the weekly job: `-max_total_time=60 -max_len=16384`. No `-seed=`
  option, so each run starts from another seed.
- Each of the 5 runs must fail with the panic. A run that passes means that a weekly run can
  miss the check.
- At least 4 of the 5 runs must fail in their first 10 s. The time counts from the start of the
  run, so the target is built first.
- When the proof does not hold, the target is changed and all 5 runs are made again. Runs of
  before the change of the target do not count.
- A change with several new checks makes the proof for each check.

Estimate, not a measurement: when 14 of 15 runs are below 10 s, as for `bplist`, about 96 of 100
proofs hold (at least 4 of 5 runs below 10 s).

Alternatives:

- One run, as in ADR 0049. Rejected: see proposal.md.
- All 5 runs in their first 10 s. Rejected: the `bplist` result, which the maintainer accepted,
  would fail about 3 of 10 proofs (estimate).
- A fixed list of seeds. Rejected: not asked for, and a seed that is fast today says nothing
  after the target changes.

### D2: A new ADR supersedes part of ADR 0049

ADR 0049 holds three decisions. Only the second one changes. ADR 0050 names that part in its
`Supersedes` field, so the other two stay in force (`docs/adr/README.md`, "Partial supersede").
The file of ADR 0049 is not changed. Its line in the index of `docs/adr/README.md` gets the note
that names ADR 0050, as the lines of ADR 0019 and ADR 0020 have.

### D3: The requirement is changed in place

The requirement keeps its name and gets a MODIFIED delta with the full block. A new scenario,
"One slow run", shows it. The description stays below the limit of 500 characters.

### D4: `CONTRIBUTING.md` step 5 names the 5 runs

The text of the step says: 5 runs, each with a new, empty folder; each run must fail with the
panic; at least 4 in their first 10 s; no `-seed=` option; else change the target and make 5 new
runs. The two commands stay as they are.

## Risks / Trade-offs

No Failure Mode Analysis: the change touches no risky surface. It changes a rule for developers
and no code.

- [5 runs take more time than one] → A run stops at the panic, so 5 runs of a check that is
  reached early take less than a minute. A proof that holds takes at most 100 s of run time.
  Only a check that is not reached costs 60 s for each run.
- [5 runs still pass a check that a small part of all runs miss] → Accepted by the maintainer.
  The weekly run is one more run each week.
- [Nobody can see that the proof was made] → Not solved by this change. ADR 0050
  lists it as a cost.
- [The three texts say different things later] → Task 3.1 compares them.

## Migration Plan

Verification target: none in code. The change is checked by reading: the ADR, the spec delta and
`CONTRIBUTING.md` step 5 say the same rule. `openspec validate --changes --strict` passes. A
change that only touches docs needs no build and no test run. Feature sets: none.

Archive the change after it is on `main`.

## Open Questions

None.
