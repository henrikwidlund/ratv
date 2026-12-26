# Design

## Context

Current State Analysis at commit `8c90195`:

- The `openspec` job of `.github/workflows/ci.yml` runs three OpenSpec commands in one step:
  `validate --changes --strict --no-interactive`, `validate --specs --strict --no-interactive`
  and `schema validate spec-driven-with-adr`. All use the pinned CLI version and
  `--ignore-scripts`.
- The schema is the copy in `openspec/schemas/spec-driven-with-adr/`
  (`openspec/README.md`, "Keeping the workflow schema the same as OpenSpec").
- The requirement "OpenSpec validation" in `openspec/specs/quality-gates/spec.md` names the
  changes, the specs and the version check, and not the schema.

## Goals / Non-Goals

**Goals:**
- The living spec states each check of the OpenSpec job.

**Non-Goals:**
- A change to CI, to the schema or to the pinned version.

## Decisions

### D1: A requirement of its own

The schema check gets the new requirement "OpenSpec schema validation", next to "OpenSpec
validation", with one scenario.

Alternative: extend the requirement "OpenSpec validation". Rejected: its text would be longer
than 500 characters, which `validate --strict` does not accept.

## Risks / Trade-offs

- The OpenSpec CLI marks its `schema` commands as experimental. A later CLI release can rename
  the command. The version is pinned, so this shows only when the version is changed, and the
  steps for that in `openspec/README.md` already use the same command.

## Migration Plan

None. Archive the change after it is on `main`.
