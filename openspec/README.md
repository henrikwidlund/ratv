# OpenSpec

This project plans non-trivial work with [OpenSpec](https://openspec.dev), a small workflow for
spec-driven development with AI coding tools: agree on _what_ and _why_ before you write code.
Project and docs: <https://openspec.dev> · <https://github.com/Fission-AI/OpenSpec>.

## What lives here

- **`changes/`** — open change proposals, each a folder of artifacts
  (`proposal → specs → design → adr → tasks`). A completed change is archived into
  `changes/archive/` after the merge to `main`, not in the pull request that implements it.
- **`specs/`** — the living capability specs of the library, which define its behavior; archiving
  a change merges its spec deltas in.
- **`schemas/spec-driven-with-adr/`** — the project's forked workflow schema (from
  [intent-driven-dev/openspec-schemas](https://github.com/intent-driven-dev/openspec-schemas)).
  Durable Architecture Decision Records live at [`docs/adr/`](../docs/adr/README.md) (immutable;
  supersede, never edit).
- **`config.yaml`** — project context and per-artifact rules (public API, bounds, failure modes,
  fuzzing, device tests, verification), injected into every artifact so authors (human or agent)
  share the same conventions.

## Working on it

**Reading needs nothing** — it is all Markdown. **Authoring** needs Node 22.20+ and the CLI:

```shell
npx @fission-ai/openspec@2.4.1 new change <slug>      # start a change (or /openspec-propose)
npx @fission-ai/openspec@2.4.1 status --change <slug> # which artifacts are done
OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate --changes --strict --no-interactive   # open changes, every check
OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate --specs --strict --no-interactive     # living specs
OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 schema validate spec-driven-with-adr           # the workflow schema
npx @fission-ai/openspec@2.4.1 archive <change>       # after the merge to main (or /openspec-archive-change)
npx @fission-ai/openspec@2.4.1 init --tools <tool> --scope project   # skills for your AI tool
```

Do not commit the skills that `init` writes. `.gitignore` covers `.agents/` and `.claude/`, the
folders it writes for Claude Code, Cursor, GitHub Copilot, Codex and Gemini CLI. Other tools write
other folders. With command delivery or the Copilot cloud files, `init` also writes into
`.cursor/`, `.gemini/` or `.github/`; do not commit those files.

New here? Start with [docs/workflow.md](../docs/workflow.md).

## Validation

`--strict` turns warnings into failures. Two of them matter when writing a requirement: its
description (the text between `### Requirement:` and its first scenario) is at most 500 characters,
and every scenario has a WHEN or GIVEN step and a THEN step. CI validates the open changes and the
living specs with `--strict`, and the workflow schema with `schema validate spec-driven-with-adr`.

## Keeping the workflow schema the same as OpenSpec

`schemas/spec-driven-with-adr/` is a copy. It comes from the community schema in
[intent-driven-dev/openspec-schemas](https://github.com/intent-driven-dev/openspec-schemas),
which is OpenSpec's built-in `spec-driven` schema plus an `adr` step. The CLI reads the copy, so
what OpenSpec changes in the instructions and templates of its built-in schema never reaches this
project by itself: updating the CLI or regenerating the skills does not change them, because the
skills fetch their instructions from the copy. Only the validation follows the CLI.

The CLI is pinned: every command in this repository names the same version, so a new OpenSpec
release changes nothing until it is adopted on purpose. The "OpenSpec version" workflow checks that
all commands outside the archived changes name a version, and the same one. The `openspec` job of CI
runs the same check on every pull request. The workflow runs on pull requests and pushes to `main`
that touch the docs, `.gitignore`, the workflows that name the version, `openspec/config.yaml` or
the check itself, and once a week. The weekly run, and a manual run, fail while OpenSpec has a newer
release and list these steps in the job summary (`python3 tools/openspec-version.py --latest` runs
the same check locally). To adopt a release, read its release notes, compare the copy with its
built-in `spec-driven` schema, and then change the version:

1. `npx @fission-ai/openspec@<new version> schema which spec-driven` prints where the built-in
   schema of that release is. Compare its `schema.yaml` and `templates/` with the copy. The copy has
   an extra `adr` artifact; its other artifacts follow the built-in ones.
2. Port what this project needs into the matching artifact of the copy. A rule the project wants
   whatever the schema says goes into `config.yaml` (`rules`) instead, where a re-sync cannot
   overwrite it.
3. Check the community schema for changes to the `adr` step as well.
4. Keep the local edit: ADRs live in `docs/adr/`, where the community schema writes `<repo>/adr/`.
   Keep the `LICENSE` file of the copy as well: it holds the license notices of both sources.
   Keep the note at the top of the `README.md` of the copy too: the rest of that file is the text
   of the community schema, and its install command is not for this repository.
5. Change the version in every command: `python3 tools/openspec-version.py --set <new version>`.
   Regenerate your local skills with the new version as well.
6. Check the result with the new version: `schema validate spec-driven-with-adr` passes;
   `openspec instructions <artifact> --change <change>` shows the expected text and no "could not
   parse" warning for `config.yaml` (a `config.yaml` the CLI cannot parse is ignored with nothing
   but that warning); `validate --changes --strict` and `validate --specs --strict` pass.

The copy matches the built-in `spec-driven` schema of the pinned OpenSpec version, plus
the `adr` step and the ADR paragraphs of the proposal, design and tasks steps.
