# Repository Guidelines for Agents

This document gives project rules for AI agents and human developers who work on ratv, the Rust
library to control Apple TV devices on the local network.
CLAUDE.md is a symlink to AGENTS.md; edit AGENTS.md only.
Also read [README.md](README.md), [CONTRIBUTING.md](CONTRIBUTING.md) and
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Rules & Boundaries

### Working with the user

- Do only what was asked; questions get answers, not edits. Be brief. Say so when you think the
  user is wrong.
- Commit, push or open a pull request only when asked.
- Run the checks of a piece of work in the checkout that holds it.
- Flag real risks. When the user has decided, follow the decision.
- Report results as they are, including failed or skipped checks.

### Always

- Keep changes small, focused, and traceable to a single feature, bug, or explicit request.
- Match the existing code style and follow Rust best practices.
- Keep performance high and allocations low. A change on a hot path keeps its allocation test
  passing (`allocations.rs`, or a unit test such as `update_allocations`).
- Bound every queue, buffer and wait. Use `tcp::connect`, `tcp::write_all` and
  `tcp::close_gracefully` for TCP (`clippy.toml` blocks the direct calls).
- Add or update a fuzz target in `fuzz/fuzz_targets` when a change touches a parser.
- Follow the wait limit rules for tests in CONTRIBUTING.md (`WAIT_LIMIT`, `// Own limit:`,
  `// No limit:`).
- Treat examples, probes and scripts as test tools, not production code: they get no edge-case
  hardening and no review rounds of their own. Tests, fake devices and fuzz targets are reviewed
  like library code.
- Run the checks CI runs (CONTRIBUTING.md) before opening a pull request.
- Add a CHANGELOG.md entry for each change that users notice, in the same commit.
- If a change affects how the library talks to the device, test it with a real Apple TV. You choose
  how to run the test, but ask first (see below); what matters is that it runs and that you check
  the results. The pull request names the Apple TV model and tvOS version (CONTRIBUTING.md). A fix
  for a quirk known only from a public report follows
  [ADR 0039](docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md) instead.
- Write code, comments and docs in short, simple American English. Comments describe the code as
  it is; they never refer to chats or to earlier versions of the code.

### Ask First

- Introduce new crates and dependencies. Name the license.
- Any contact with a real device: each probe, example or test run against an Apple TV, also a
  read-only one. A run can sleep the device, hold Siri, type text or add a pairing.
- Large refactors, cross-cutting changes, or breaking changes to the public API. Breaking changes
  are allowed until the first stable release, but they need approval.

### Never

- Introduce dependencies using non-compatible licenses.
- Log PINs or credential keys, also with `sensitive-logs`. Text input and account data are logged
  only with `sensitive-logs`, for tests and debugging. Audio is never logged.
- Put IP addresses, device names, email addresses or other details of a test setup into a file
  that is committed.
- Edit an accepted ADR; supersede it with a new one instead.
- Put a link to a session of a coding agent, or the id of one, into a commit message, a pull
  request or a comment.

---

## Specification workflow

Non-trivial work is planned as an **OpenSpec change** under
[`openspec/changes/<slug>/`](openspec/README.md) before it is implemented. Read
[docs/workflow.md](docs/workflow.md) before creating one.

- **Implementing a change:** read its `proposal.md`, `design.md`, `specs/**/spec.md`, `adr.md` and
  `tasks.md` in full first, and the ADRs in [docs/adr/](docs/adr/README.md). Work through `tasks.md`
  in order and do not exceed its scope. Re-verify every `file:line` reference in `design.md`
  against the current source.
- **Blocked?** If an Open Question in `design.md` blocks you, or an approval a task needs is
  missing, stop and report it. When the code must differ from the artifacts, change the artifacts
  in the same pull request; do not only change the code.
- **Do not archive a change in its implementation pull request.** Archiving happens after the
  merge to `main`: it merges the requirements into the living specs under `openspec/specs/`.
- **Durable decisions** become new, immutable ADRs in [docs/adr/](docs/adr/README.md). Anything
  narrower belongs in the change's `design.md`.
- **Authoring needs Node 22.20+** and the pinned CLI (`npx @fission-ai/openspec@2.4.1`). The skills
  for a coding agent are installed per developer
  (`npx @fission-ai/openspec@2.4.1 init --tools <tool> --scope project`). Do not commit them
  ([openspec/README.md](openspec/README.md) lists the folders that `.gitignore` covers).

`openspec/config.yaml` carries the project's conventions and the CLI injects them into every
artifact.

---

## General Engineering Rules

### Think Before Coding

- State your assumptions. If uncertain, ask.
- If there are several readings of a request, present them; do not pick one silently.
- If a simpler approach exists, say so and propose it.

### Simplicity First

- No features beyond what was requested.
- No abstractions for single-use code.
- No options or configuration that were not requested.

### Surgical Changes

- Touch only what the request needs. Do not change nearby code, comments, or formatting.
- Do not refactor code that works.
- Never remove a comment unless what it says is resolved.
- Remove imports, variables, or functions that **your** changes made unused. Mention other unused
  code in the pull request; do not delete it unless asked.
