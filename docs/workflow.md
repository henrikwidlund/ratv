# Development workflow — plan first, then implement

This project uses a **spec-driven** workflow with [OpenSpec](https://openspec.dev): a non-trivial
change is first written down as a _change_, and agents and humans then build what it describes.
The durable decisions made during the work are recorded as
[Architecture Decision Records (ADRs)](adr/README.md).
This page shows the main flow; the details are in [openspec/README.md](../openspec/README.md)
and the project's own copy of the workflow schema at
`openspec/schemas/spec-driven-with-adr/`. The decision to adopt it is
[ADR 0001](adr/0001-adopt-openspec.md).

## The flow

```mermaid
flowchart TD
    T(["Trigger: GitHub issue, feature request, review finding"]) --> SMALL{"Trivial?"}
    SMALL -->|"Yes: typo, simple fix"| PR["Fix (+ CHANGELOG entry if users notice it), PR"]
    SMALL -->|"No"| PROP["Propose a change (/openspec-propose)"]
    PROP --> ART["Fill artifacts<br/>proposal → specs → design → adr → tasks"]
    ART --> IMPL["Apply in phases<br/>all CI checks pass"]
    IMPL --> MERGE["Pull request<br/>review, then merge to main"]
    MERGE --> ARCH["Archive after the merge (/openspec-archive-change)<br/>deltas merge into openspec/specs/"]
    ART -. "durable decisions" .-> ADR["Record as ADRs<br/>docs/adr/NNNN"]
    IMPL -. "durable decisions" .-> ADR
```

The `/openspec-...` names are skills of a coding agent, see [Tooling](#tooling). Without an
agent, use the CLI commands in [openspec/README.md](../openspec/README.md#working-on-it).

## What is a change

A **change** under [`openspec/changes/`](../openspec/changes) is the plan for one piece of work:

- `proposal.md` — why, what changes, which capabilities are new or modified, impact, the
  Apple TV protocol messages and tvOS versions it depends on, new dependencies with their
  licenses.
- `specs/<capability>/spec.md` — the behavior delta (`ADDED` / `MODIFIED` / `REMOVED`
  requirements with WHEN/THEN scenarios) against the living specs in `openspec/specs/`.
- `design.md` — how: Current State Analysis against a named commit, the public API as Rust
  signatures, decisions with alternatives, the bounds it introduces, a Failure Mode Analysis where
  the change touches a risky surface (pairing and encryption, wire codecs and parsers, the
  connection, shutdown, Siri audio streaming, the public API, allocations on hot paths), and the
  verification target.
- `adr.md` — the ADR review manifest: which in-force ADRs were read, which new ADRs were written.
- `tasks.md` — the phased checklist that `/openspec-apply-change` works through, including the
  unit tests, the fuzz targets, the rustdoc, the tests with a real Apple TV and the
  `CHANGELOG.md` entry.

`openspec/config.yaml` injects the project conventions into every artifact, so an author does not
have to remember them.

A **trivial** fix (a typo, a one-line guard, a doc correction) does not need a change: fix it,
add the `CHANGELOG.md` entry if users notice it, open the PR. If you are not sure, the question
"would a reviewer want to see the intended behavior written down before reading the diff?"
decides.

## The living specs

[`openspec/specs/`](../openspec/specs) describes what the library _does_, one capability per
folder. Do not edit it by hand; it changes when a change is archived. The exception is the
`## Purpose` section of an existing capability: edit it in the living spec directly, because
its delta is ignored. A change that alters released behavior carries a `MODIFIED` delta for the
affected capability, which makes the behavior change reviewable next to the code.

## Applying a change

- Complete the artifacts, then **apply** — work through the `tasks.md` checklist. Every pull
  request passes the checks CI runs.
  [CONTRIBUTING.md](../CONTRIBUTING.md#checks-before-a-pull-request) has the commands.
- A change that affects how the library talks to the device is also tested with a real Apple TV.
  The developer chooses how to run the test; what matters is that it runs and that the developer
  checks the results. The pull request names the Apple TV model and tvOS version. A fix for a
  quirk known only from a public report follows
  [ADR 0039](adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md)
  instead.
- When the implementation has to differ from the change, update the **change's artifacts** in the
  same PR. Do not write code that differs from them without saying so.
- A change is **archived after its pull request has merged**, not in that pull request: archiving
  merges its spec deltas into `openspec/specs/` and moves the folder to `openspec/changes/archive/`,
  which would claim behavior that has not been merged.
- `CHANGELOG.md` stays the user-facing record of every release; the archived change is the
  engineering record.

## Handing a change to an agent

Point the agent at the change and let it read all of it first:

```text
Implement the OpenSpec change `<slug>`: read proposal.md, design.md, every spec delta, adr.md and
tasks.md under openspec/changes/<slug>/ and the ADRs in docs/adr/ first, then work through tasks.md
in order. Stop and ask if an Open Question or a missing approval blocks a task.
```

## Recording decisions (ADRs)

Durable decisions are recorded as **Architecture Decision Records** in
[docs/adr/](adr/README.md) — one short file per decision (Context / Decision / Consequences).
Write an ADR when a choice is worth being able to find later on its own: a technology or pattern
the library commits to, a boundary of the public API, a "we are deliberately _not_ doing X".

| What it is                                              | Where it goes                         |
| ------------------------------------------------------- | ------------------------------------- |
| Behavior a user of the library can observe              | a spec delta, then `openspec/specs/`  |
| How one change is built, with the alternatives weighed  | the change's `design.md`              |
| A decision that binds future changes                    | a new ADR in `docs/adr/`              |
| A convention every artifact has to follow               | `openspec/config.yaml`                |
| What a user of the library notices in a release         | `CHANGELOG.md`                        |

In short: a **change** describes _work to build_; an **ADR** records _a decision and the
reason for it_. ADRs are **immutable** once accepted — a new decision is a _new_ ADR whose
`Supersedes:` field names the old one; the schema's `design` and `adr` steps follow those links
to find the ADRs that are in force. When the field names only some parts of the old ADR, the rest
of it stays in force ([docs/adr/README.md](adr/README.md)).

## Reviews of ADRs, docs and specs

A review of prose can go on for many rounds and find only wording points. This rule stops that.
When two review rounds in a row find only wording points, a later round blocks only on:

- real errors,
- text that is easy to misread,
- gaps that could cause problems later.

List pure wording points. Do not start a new round for them.

## Tooling

**Reading needs nothing** — it is all Markdown. **Authoring** needs Node 22.20+ and the OpenSpec CLI
(`npx @fission-ai/openspec@2.4.1`). OpenSpec works with many AI coding tools — Claude Code, Cursor,
GitHub Copilot, Codex, Gemini CLI and others — and without any:
`npx @fission-ai/openspec@2.4.1 init --tools <tool> --scope project` installs the skills for the
tool you use (`npx @fission-ai/openspec@2.4.1 init --help` lists the tools), among them
`/openspec-propose`, `/openspec-apply-change`, `/openspec-archive-change` and the `/openspec`
router, which picks the skill for a request in plain words. Do not commit the generated files;
`.gitignore` covers the skill folders of the tools named here (`.agents/`, `.claude/`);
openspec/README.md names the other folders that `init` can write. See
[openspec/README.md](../openspec/README.md), which also describes the
[validation](../openspec/README.md#validation) a change has to pass and how the [workflow schema is
kept the same as OpenSpec](../openspec/README.md#keeping-the-workflow-schema-the-same-as-openspec):
the schema is a copy, and updating the CLI does not update it. Every coding agent reads
[AGENTS.md](../AGENTS.md) in the repository root (`CLAUDE.md` links to it).
