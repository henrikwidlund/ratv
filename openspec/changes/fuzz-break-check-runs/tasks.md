# Tasks

The change touches only docs and the spec. No phase adds or changes Rust code, so there are no
unit tests, no fuzz target and no allocation test.

## 1. Plan

- [x] 1.1 `quality-gates`: MODIFIED requirement "The reach of a new fuzz check is proved" with 5 runs; `openspec validate --changes --strict` passes
- [x] 1.2 `docs/adr/0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md`, its line in `docs/adr/README.md` and the note in the line of ADR 0049; `git diff` shows no change to the file of ADR 0049
- [x] 1.3 The maintainer approves ADR 0050 (2026-12-29)

## 2. `CONTRIBUTING.md`

- [ ] 2.1 Step 5 names the rule as in design.md D4: 5 runs, each with a new, empty folder; each run must fail with the panic; at least 4 in their first 10 s; no `-seed=` option; else change the target and make 5 new runs. The two commands stay as they are

## 3. Checks

- [ ] 3.1 ADR 0050, the spec delta and `CONTRIBUTING.md` step 5 say the same rule: 5 runs of 60 s, each with a new, empty folder; each run fails with the panic; at least 4 in their first 10 s; no `-seed=` option; else 5 new runs
- [ ] 3.2 No rustdoc: no public item changes
- [ ] 3.3 No `CHANGELOG.md` entry: users notice nothing
- [ ] 3.4 No test with a real Apple TV: nothing on the wire changes
- [ ] 3.5 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate --changes --strict --no-interactive` passes

## Workflow follow-up

- Archive the change after it is on `main`, in its own commit, and run `validate --specs --strict` after it.
