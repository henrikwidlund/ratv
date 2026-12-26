# Proposal

## Why

The OpenSpec job of CI also validates the workflow schema `spec-driven-with-adr` (commit
`587a404`). The requirement "OpenSpec validation" of `quality-gates` names only the open changes
and the living specs. So the spec does not say that a broken schema fails CI, and a later edit of
the job could drop the check without a spec change.

## What Changes

- New requirement "OpenSpec schema validation" in `quality-gates`, with one scenario.

Not a breaking change. No change to the library code and no change to CI: the check is already
there. Users notice nothing, so no `CHANGELOG.md` entry.

Protocol messages: none. No test with a real Apple TV: nothing on the wire changes.

No new dependencies. No new action.

## Capabilities

### New Capabilities

### Modified Capabilities

- `quality-gates`: CI also validates the workflow schema of the project.

## Impact

- Specs: `openspec/specs/quality-gates/spec.md` when the change is archived.
- CI: none. `.github/workflows/ci.yml`, `CONTRIBUTING.md`, `docs/workflow.md` and
  `openspec/config.yaml` already name the command.
- Docs: the section "Validation" of `openspec/README.md` names the schema check.
