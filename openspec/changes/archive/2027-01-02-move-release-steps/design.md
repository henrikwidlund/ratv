# Design

## Context

See `proposal.md` for the reason. Current State Analysis at commit `f85aaf7`:

- `CONTRIBUTING.md:335-412`: the section "Release" with "Setup for the first release" and "Steps
  for each release". `CONTRIBUTING.md:24-26`: the three lines of the table of contents for it.
- `openspec/specs/release-and-licensing/spec.md:66-68`, requirement "Publish with trusted
  publishing": "as CONTRIBUTING ("Setup for the first release") describes".
- `docs/adr/0031-releases-come-from-tags.md:13-14` (context) and `:34-35` (decision): CONTRIBUTING
  ("Release"), and "The first release is done by hand as CONTRIBUTING describes". Its header
  table links to `CONTRIBUTING.md`.
- `docs/adr/0035-ci-builds-the-docs-as-docs-rs-does.md:24` (decision): "The release steps in
  CONTRIBUTING still build the docs this way before a tag".
- `docs/adr/0043-provenance-is-attested-in-its-own-job.md:9`: the header table links to
  `CONTRIBUTING.md`. The text of the ADR does not name it.
- `docs/adr/README.md:147`: a link to `CONTRIBUTING.md#release`.
- No other file outside the archived changes links to the section or names it: not `AGENTS.md`,
  the READMEs, `docs/workflow.md`, `docs/ARCHITECTURE.md`, `openspec/`, `tools/` or `.github/`.
- The section has no OpenSpec command, so `tools/openspec-version.py` checks nothing in it.

No public API changes, so there are no Rust signatures to show.

## Goals / Non-Goals

**Goals:**

- The release steps are in `docs/release.md`, with the same text.
- `CONTRIBUTING.md` has no release section and links to the new file.
- The spec, the ADR index and a new ADR name the new place.

**Non-Goals:**

- A change to a release step, to `release.yml` or to a check.
- An edit of an accepted ADR or of an archived change.
- A new wording of the moved text.

## Decisions

1. **The file is `docs/release.md`.** The other docs for contributors and maintainers are in
   `docs/`.
   Alternative: `RELEASE.md` in the repository root. Rejected: the root holds the files that a
   tool or GitHub looks for there.
2. **The text moves with no change**, except that each heading goes one level up and the first
   line says "This page" where it said "This part". The paths in the text are not links, so they
   stay right.
3. **A new ADR 0053 supersedes the parts of ADR 0031 and ADR 0035 that name the file.**
   Alternative: write no ADR and read the old text as still true. Rejected: the old ADRs would
   point to a section that does not exist, and no file would say where it went.
4. **ADR 0043 is not superseded.** It names `CONTRIBUTING.md` only in its header table, not in
   what it decides. ADR 0053 tells the reader where that link leads now.
5. **`CONTRIBUTING.md` keeps one line**, in the list "Where to find what": a link to
   `docs/release.md`.
   Alternative: keep a short "Release" section with only the link. Rejected: the list already
   has this role for the other docs.
6. **The requirement is changed with `MODIFIED`.** No scenario title changes, so the block holds
   the full requirement, word for word except the name of the file.
7. **The command in release step 3 still names `CONTRIBUTING.md`.** That file still has lines
   that name the minimum Rust version. `docs/release.md` has none.

Bounds: none are added. Failure Mode Analysis: not needed, no risky surface is touched.

## Risks / Trade-offs

- A link from outside the repository to `CONTRIBUTING.md#release` no longer finds the section.
  The list "Where to find what" in the same file leads to the new place.
- Older ADRs and archived changes still name CONTRIBUTING. ADR 0053 says how to read them.

## Migration Plan

None. Verification: `python3 tools/openspec-version.py`, the OpenSpec validate commands, and a
search for `CONTRIBUTING.md#release` and for "Setup for the first release" next to CONTRIBUTING,
with no match outside the accepted ADRs and the archived changes after the archive.

## Open Questions

None.
