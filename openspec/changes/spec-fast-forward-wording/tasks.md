# Tasks

## 1. Docs

- [x] 1.1 `docs/ARCHITECTURE.md`, "Terms": the entry "Scan" names only ADR 0020 as the place that says "scan speed" and "scan rates"

- [x] 1.2 Rustdoc of `set_playback_rate` in `crates/ratv/src/apple_tv.rs` and `crates/ratv/src/mrp.rs`: "after fast forward or rewind" in place of "after a scan"

## 2. Checks

- [x] 2.1 No unit test, fuzz target, device test or `CHANGELOG.md` entry: only words change
- [x] 2.4 `tools/fmt-comments.sh --check` passes
- [x] 2.2 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate spec-fast-forward-wording --strict --no-interactive` passes
- [x] 2.3 `python3 tools/openspec-version.py` passes

## Workflow follow-up

- Archive the change in its own commit right after the work commit.
- After the archive, check that `openspec/specs/` has no "scan speed" and no "scan rate".
