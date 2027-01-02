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
- Match the existing code style. The lints in `Cargo.toml` and `clippy.toml` must pass.
- Use modern language features that `rust-version` in `Cargo.toml` allows.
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
- Run the checks CI runs ([CONTRIBUTING.md](CONTRIBUTING.md#checks-before-a-pull-request)) before
  opening a pull request.
- Add a CHANGELOG.md entry for each change that users notice, in the same commit.
- Update the docs in the same commit when a change makes them wrong or adds something that
  belongs in them: rustdoc, `crates/ratv/README.md`, the READMEs of the other crates,
  `docs/ARCHITECTURE.md`, `docs/device-notes.md`, `docs/protocol-notes.md`,
  `docs/mrp-virtual-touch.md` and each other doc that the change makes wrong (for example
  `CONTRIBUTING.md` when a check changes, or [docs/release.md](docs/release.md) when a release
  step or `release.yml` changes). ADRs and `openspec/specs/` have their own rules
  ([docs/workflow.md](docs/workflow.md)).
  [ADR 0051](docs/adr/0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md)
  says what the README, the notes files and `docs/ARCHITECTURE.md` hold.
- If a change affects how the library talks to the device, test it with a real Apple TV. You choose
  how to run the test, but ask first (see below); what matters is that it runs and that you check
  the results. The pull request names the Apple TV model and tvOS version (CONTRIBUTING.md). A fix
  for a quirk known only from a public report follows
  [ADR 0039](docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md) instead.
- A device test script sends each action itself when a command can do it, and logs each command
  with its time. A person acts only where no command can do it, and only on a cue from the script.
- Write code, comments, docs, issues, pull request texts and reviews in short, simple American
  English. Comments describe the code as it is; they never refer to chats or to earlier versions
  of the code.
- In issues, pull request texts and reviews, start each point with what goes wrong and why, then
  the ask. On GitHub, write each paragraph as one line; do not wrap at a fixed width.
- Make one commit per logical change. [Commit Messages](CONTRIBUTING.md#commit-messages) has the
  form of the message.
- A pull request says so when AI was used to write the change. Whether a commit message says so
  is the choice of the developer.
- When the work is done, delete what you made for it: scratch clones, temporary probe files,
  helper scripts, temporary target folders, finished worktrees. Delete only what you made.

### Ask First

- Introduce new crates and dependencies. Name the license.
- Any contact with a real device: each probe, example or test run against an Apple TV, also a
  read-only one. A run can sleep the device, hold Siri, type text or add a pairing.
- Large refactors, cross-cutting changes, or breaking changes to the public API. Breaking changes
  are allowed until the first stable release, but they need approval.

### Never

- Introduce dependencies with licenses that `deny.toml` does not allow.
- Log PINs or credential keys, also with `sensitive-logs`. Text input and account data are logged
  only with `sensitive-logs`, for tests and debugging. Audio is never logged.
- Put IP addresses, device names, email addresses or other details of a test setup into a file
  that is committed.
- Edit an accepted ADR; supersede it with a new one instead.
- Put a link to a session of a coding agent, or the id of one, into a commit message, a pull
  request or a comment.

### Reviews

- Review Rust code for: bugs, inconsistencies (docs and comments against code, parallel code
  paths), edge cases, whether fuzzing is needed or a fuzz target needs an update, APIs that are
  hard to use, performance and allocations. Read the full diff, tests included. Report each point,
  also a point with no findings. This covers library code, tests, fake devices and fuzz targets;
  examples, probes and scripts get no review rounds (see Always).
- Get a review before you offer a commit. After each fix round, get a full review again, until a
  full review finds nothing new. Each review is done by a reviewer who did not write the change.
- A reviewer changes no file and runs no build or test. It checks each finding against the spec
  and the code before reporting it. When the same kind of finding comes again, find and fix its
  cause.
- Reviews of ADRs, docs and specs have a
  [stop rule](docs/workflow.md#reviews-of-adrs-docs-and-specs).

### Checks

- Do not run cargo build, test or clippy while code is still being edited. During review rounds,
  run only the checks for what changed. Run the full check set
  ([CONTRIBUTING.md](CONTRIBUTING.md#checks-before-a-pull-request)) once, after a full review
  finds nothing new. A failure there starts one more fix round.
- Build with the dev profile. Use a release build only when the result depends on it. Run the
  touched tests in one call per crate.
- A change that only touches comments or docs needs no build or test run, except for the checks
  in this table. Run the checks of each row that applies. The commands are in
  [CONTRIBUTING.md](CONTRIBUTING.md#checks-before-a-pull-request).

  | The change touches | Run |
  | --- | --- |
  | A code block in a doc comment or in `crates/ratv/README.md` | The doctests (`cargo test --doc`) |
  | A link in a doc comment | `cargo doc` |
  | A comment in Rust code | `tools/fmt-comments.sh --check` |
  | A `// Own limit:` or `// No limit:` comment in test code | The test `crates/ratv/tests/wait_limit.rs` |
  | A `.md` file | `python3 tools/openspec-version.py` |
  | A file under `openspec/` | The OpenSpec validate commands |
- A git worktree uses the target folder of the main checkout (`CARGO_TARGET_DIR`).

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
- Check a claim before you state it or act on it, also a claim from another agent, a README or a
  doc. Until then, mark it as "not checked" and name its source.
- If there are several readings of a request, present them; do not pick one silently.
- If a simpler approach exists, say so and propose it.

### Simplicity First

- No features beyond what was requested.
- No abstractions for single-use code.
- No options or configuration that were not requested.

### Surgical Changes

- Touch only what the request needs. Do not change nearby code, comments, or formatting.
- Do not refactor code that works.
- Report a problem that you find outside the request; do not fix it unless asked.
- Never remove a comment unless what it says is resolved.
- Remove imports, variables, or functions that **your** changes made unused. Mention other unused
  code in the pull request; do not delete it unless asked.
