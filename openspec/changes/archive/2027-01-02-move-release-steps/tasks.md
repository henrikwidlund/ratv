# Tasks

## 1. Move the text

- [x] 1.1 Create `docs/release.md` with the text of the section "Release" of `CONTRIBUTING.md`, each heading one level up
- [x] 1.2 Remove the section and its three lines in the table of contents from `CONTRIBUTING.md`; add a link to `docs/release.md` to the list "Where to find what"

## 2. ADR

- [x] 2.1 Write `docs/adr/0053-the-release-steps-are-in-docs-release-md.md`
- [x] 2.2 `docs/adr/README.md`: add ADR 0053 to the table and to the topic "Licenses and releases", add the part supersede to the rows of ADR 0031 and ADR 0035, and link the release steps to `docs/release.md`

## 3. Checks

- [x] 3.1 No code, unit test, fuzz target, rustdoc, device test or `CHANGELOG.md` entry: only the place of a doc text changes
- [x] 3.2 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate move-release-steps --strict --no-interactive` passes
- [x] 3.3 `python3 tools/openspec-version.py` passes

## Workflow follow-up

- Archive the change in its own commit right after the work commit.
- After the archive, check that no file outside the accepted ADRs and the archived changes names
  `CONTRIBUTING.md` as the place of the release steps.
