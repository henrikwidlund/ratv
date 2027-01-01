# Tasks

## 1. Checks

- [x] 1.1 No code, unit test, fuzz target, rustdoc, device test or `CHANGELOG.md` entry: only words of one spec sentence change
- [x] 1.2 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate spec-tested-tvos-wording --strict --no-interactive` passes
- [x] 1.3 `python3 tools/openspec-version.py` passes

## Workflow follow-up

- Archive the change in its own commit right after the work commit.
- After the archive, check that no file outside the archived changes says "recent tvOS".
