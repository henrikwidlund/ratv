# ADR 0050 — The reach of a fuzz check is proved with five runs

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted, supersedes part of ADR 0049                               |
| **Supersedes** | [ADR 0049](0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md), only the second part of its decision: "The reach of a new fuzz check is proved" |
| **Date**       | 2026-12-29                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0006](0006-parsers-are-fuzzed.md), `quality-gates`, OpenSpec change `fuzz-break-check-runs`, [CONTRIBUTING.md](../../CONTRIBUTING.md) |

## Context

[ADR 0049](0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md) proves the reach of a new
fuzz check with one run: with a temporary panic at the check, a 60 s run with no stored corpus
must fail in its first 10 s.

Each run starts from another random seed, and the time to the panic changes much from run to
run. Measured on 2026-12-29 on macOS for the `bplist` target, with the same code in each run:
15 runs took from 1.3 s to 15.4 s. 14 of the 15 were below 10 s.

So one run proves little. One fast run can hide a check that most runs reach late or not at all.
One slow run can fail a check that almost every run reaches in time.

## Decision

**The reach of a new fuzz check is proved with 5 runs.** A change that adds a fuzz target, or a
check to one, puts a temporary panic at the check and makes 5 runs of 60 s. Each run has no
stored corpus: it starts with a new, empty folder for the inputs.

- Each of the 5 runs must fail with that panic.
- At least 4 of the 5 runs must fail in their first 10 s.
- No run sets a seed. The time counts from the start of the run, so the target is built before the
  first run.

The rest of the 60 s is the margin for a slower computer, such as the one of the weekly run. When
the proof does not hold, the target is changed and all 5 runs are made again. The panic is not
committed.

The other parts of ADR 0049 stay in force: a target builds the parts of the input that a short
run does not find, and no dictionary and no committed seed inputs are added.

Reason: a decision of the maintainer (2026-12-29), after the measurement above.

## Consequences

**Positive**

- A check that many runs miss is unlikely to pass the proof.
- One slow run does not fail a check that the other runs reach in time.

**Negative / costs**

- A proof needs 5 runs for each new check. A run stops at the panic, so 5 runs that reach the
  check early take less than a minute in total. A proof that holds takes at most 100 s of run
  time. A check that is not reached costs 60 s for each run.
- 5 runs still do not show a check that is missed in a small part of all runs.
- The proof is made by hand. No tool and no CI job checks that it was made.
