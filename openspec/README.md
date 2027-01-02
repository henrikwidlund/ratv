# OpenSpec

New here? Start with [docs/workflow.md](../docs/workflow.md).

This project plans non-trivial work with [OpenSpec](https://openspec.dev), a small workflow for
spec-driven development with AI coding tools: agree on _what_ and _why_ before you write code.
Project and docs: <https://openspec.dev> · <https://github.com/Fission-AI/OpenSpec>.

## What lives here

- **`changes/`** — open change proposals, each a folder of artifacts
  (`proposal → specs → design → adr → tasks`). A completed change is archived into
  `changes/archive/` after the merge to `main`, not in the pull request that implements it.
- **`specs/`** — the living capability specs: the main record of what the library does.
  Archiving a change merges its spec deltas in. [The specs](#the-specs) lists them.
- **`schemas/spec-driven-with-adr/`** — the project's own copy of the workflow schema (from
  [intent-driven-dev/openspec-schemas](https://github.com/intent-driven-dev/openspec-schemas)).
  Its [README.md](schemas/spec-driven-with-adr/README.md) is the README of the upstream schema.
- **`config.yaml`** — project context and per-artifact rules (public API, bounds, failure modes,
  fuzzing, device tests, verification), injected into every artifact so authors (human or agent)
  share the same conventions.

Outside this folder:

- **[`docs/adr/`](../docs/adr/README.md)** — the durable Architecture Decision Records (ADRs).
  An ADR is immutable: supersede it, never edit it.

## The specs

`specs/` has one folder per capability, 21 in all. Each `spec.md` starts with a `## Purpose` and
then lists the requirements with their scenarios. The terms that the specs use are explained in
[docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md#terms). When a change that adds a capability is
archived, add its row to the tables here and update the count.

### The handle, errors and logs

| Spec | What it covers |
| --- | --- |
| [apple-tv-handle](specs/apple-tv-handle/spec.md) | One handle that connects Companion and MRP, picks the protocol for each call and adds a missing protocol later |
| [error-model](specs/error-model/spec.md) | Typed errors and the checks that tell a caller what to do next |
| [logging-and-privacy](specs/logging-and-privacy/spec.md) | What the library logs, at which level and in which span, and what it keeps out of logs and `Debug` output |

### Find, pair and connect

| Spec | What it covers |
| --- | --- |
| [device-discovery](specs/device-discovery/spec.md) | Finds Apple TV devices with mDNS, also when multicast is blocked and over IPv6 |
| [hap-pairing](specs/hap-pairing/spec.md) | Pairing with the PIN, the credentials, the check of each connection and the frame encryption |
| [connection-lifecycle](specs/connection-lifecycle/spec.md) | The rules that both clients share for connect, time limits, the outbox, close and drop |
| [companion-connection](specs/companion-connection/spec.md) | The Companion connection: frames, encryption, the connect steps, the session and the event stream |
| [mrp-connection](specs/mrp-connection/spec.md) | The MRP connection over AirPlay 2: the control, event and data connections, keep-alive, requests and the message stream |
| [wire-codecs](specs/wire-codecs/spec.md) | The wire formats TLV8, OPACK and binary property lists, with bounds for data from a device |

### Control

| Spec | What it covers |
| --- | --- |
| [keys-and-touch](specs/keys-and-touch/spec.md) | Remote control keys and touch input, and the release of each pressed key and each touch |
| [device-services](specs/device-services/spec.md) | The Companion services: power, apps, user accounts and text input, and the flags of the current app and screen |
| [playback-control](specs/playback-control/spec.md) | Playback calls that follow the commands that the app says it supports, and the call that plays Apple Music songs |
| [volume-and-outputs](specs/volume-and-outputs/spec.md) | Volume, mute and the AirPlay output devices |
| [siri-voice-input](specs/siri-voice-input/spec.md) | Hold Siri, send recorded voice and release it |

### Now playing

| Spec | What it covers |
| --- | --- |
| [mrp-now-playing](specs/mrp-now-playing/spec.md) | The now playing value from MRP: item, state, rate, position, languages, chapters, play queue and commands |
| [companion-now-playing](specs/companion-now-playing/spec.md) | The now playing value from Companion: faster than MRP, with less data |
| [merged-now-playing](specs/merged-now-playing/spec.md) | The one value of `AppleTv` that combines MRP and Companion, and the empty value when nothing plays |
| [artwork](specs/artwork/spec.md) | The image of the item that plays, over MRP, as a sized URL, or from Companion |

### Build, checks and releases

| Spec | What it covers |
| --- | --- |
| [build-features-and-platforms](specs/build-features-and-platforms/spec.md) | The cargo features, the protocol crates, the supported platforms and Rust versions, and the build profiles |
| [quality-gates](specs/quality-gates/spec.md) | The checks that every change must pass, and the test rules that keep them reliable |
| [release-and-licensing](specs/release-and-licensing/spec.md) | How a version is published and what each package ships: the release workflow, licenses, the audit and the security policy |

### Where is ...?

Some topics are spread over several specs:

- **Now playing:** the MRP value in [mrp-now-playing](specs/mrp-now-playing/spec.md), the
  Companion value in [companion-now-playing](specs/companion-now-playing/spec.md), the value of
  `AppleTv` that combines them in [merged-now-playing](specs/merged-now-playing/spec.md), the
  image in [artwork](specs/artwork/spec.md).
- **Which protocol a call uses:** the rule and the error without the protocol in
  [apple-tv-handle](specs/apple-tv-handle/spec.md), the calls in
  [keys-and-touch](specs/keys-and-touch/spec.md),
  [device-services](specs/device-services/spec.md),
  [playback-control](specs/playback-control/spec.md),
  [siri-voice-input](specs/siri-voice-input/spec.md) and
  [volume-and-outputs](specs/volume-and-outputs/spec.md).
- **Connect, time limits and close:** the rules for both clients in
  [connection-lifecycle](specs/connection-lifecycle/spec.md), the steps of each protocol in
  [companion-connection](specs/companion-connection/spec.md) and
  [mrp-connection](specs/mrp-connection/spec.md).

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
