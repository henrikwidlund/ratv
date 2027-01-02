# Architecture Decision Records

An **ADR** records _one_ architectural or engineering decision, its context, and its consequences,
so that the reason for the decision can still be found later. When a future reader asks "why is it
built this way?", the answer is in an ADR, not only in the memory of the people who made it.

These are the project's **durable** decisions. They are outside `openspec/` on purpose: a change is
archived when its work is done, a decision stays. The OpenSpec `spec-driven-with-adr` schema writes
and reviews them here. The design step reads the ADRs that are in force (it follows the
`Supersedes:` links), and the adr step after it records new ones. See
[docs/workflow.md](../workflow.md) and [openspec/README.md](../../openspec/README.md).

## How to read an ADR

- **Start at the [index](#index).** The `Status` line inside an ADR file is never updated. Only
  the row of the ADR in the index says whether a later ADR replaced the ADR or a part of it.
- **Header table.** `Supersedes` names the older ADRs, or the parts of them, that this ADR
  replaces. `Related` names the OpenSpec change, specs, commits, files and other ADRs that
  belong to the decision.
- **Sections.** Context, Decision and Consequences. The rejected options are under
  "Alternatives considered" in the Decision section, in the ADRs that have them.
- **A name with hyphens in backticks in `Related`**, for example `playback-control`, names a
  spec. The name is the folder of the spec: `openspec/specs/<name>/spec.md`. A short hex id in
  backticks is a commit.
- **change `<slug>`** names an OpenSpec change. After the change is archived, its folder is
  `openspec/changes/archive/<date>-<slug>/`; before that, `openspec/changes/<slug>/`. Older ADRs
  link the folder.
- **"reconstructed"** marks a reason that was not written down when the decision was made. It
  was written later.
- **Terms.** The words that the ADRs use for the parts of the library are explained in the
  [terms list](../ARCHITECTURE.md#terms).

## Conventions

These rules hold for new ADRs. Older ADRs are not changed to meet them.

- **Path and name:** `docs/adr/NNNN-kebab-title.md`. `NNNN` has leading zeros and goes up by
  one for each new ADR. A number is never used twice, and a file is never renamed after the merge,
  because other files link to it.
- **One decision per record.** If it needs two decisions, it needs two ADRs. A title with "and"
  or "with" can be a sign that the record holds two decisions. Check it, and split the record if
  it does.
- **Format:** title, a small header table (Status, Supersedes, Date, Deciders, Related), then
  Context / Decision / Consequences.
- **Immutable once accepted.** Do not change what an accepted ADR decides. Record a **new** ADR
  whose `Status` is "accepted, supersedes ADR-NNNN" and whose `Supersedes:` field names the old
  one, and do not change the old file. ADRs are history. The `Status` line of the old file is not
  updated either: add the supersede to the rows of both ADRs in the [index](#index).
- **Partial supersede.** A new ADR can replace only some parts of an old one. Its `Supersedes:`
  field then names them, for example "ADR NNNN, only item 2". The rest of the old ADR stays in
  force. The new ADR's `Status` then is, for example, "accepted, supersedes part of ADR-NNNN".
- **A reference to an ADR is a link** to the file of that ADR, in `Supersedes`, in `Related` and
  in the text. The `Status` line has the number only.
- **An ADR of another repository** is cited with the name of the repository and a full link,
  never as a bare "ADR NNNN".
- **Cite the commit or the name of the change**, not `[Unreleased]` of `CHANGELOG.md`: a release
  moves that section to its version.
- **Full words.** State each reason and each rejected option in full words. Do not point to
  option labels, to notes of a talk or to finding ids that are not in the repository.
- **Index.** Add each new ADR to the table and to at least one topic in the [index](#index).
- **Keep it short.** An ADR is a short text. If it needs much more than a page, it is probably a
  change, not an ADR.

## Index

The `Status` line inside an ADR file is never updated. The row in this index says whether a later
ADR replaced the ADR or a part of it. Read the row before you rely on an ADR.

### By topic

Each ADR is in at least one topic. "(superseded)" marks an ADR that a later ADR replaced in full.

- **Workflow and docs:**
  [0001](0001-adopt-openspec.md),
  [0017](0017-readme-for-users-architecture-for-contributors.md) (superseded),
  [0051](0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md)
- **Crates and build:**
  [0002](0002-protocol-crates-are-sans-io.md),
  [0003](0003-one-crate-per-protocol-layer.md),
  [0013](0013-mrp-code-is-generated-and-committed.md),
  [0026](0026-pure-rust-edition-2024-msrv-1-100.md),
  [0027](0027-strict-workspace-lints.md)
- **Protocol research and device evidence:**
  [0004](0004-bunatv-first-pyatv-second-the-device-decides.md),
  [0019](0019-features-that-fail-on-the-device-are-not-shipped.md),
  [0023](0023-tvos-quirks-are-handled-only-with-device-evidence.md) (superseded),
  [0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md),
  [0041](0041-relative-volume-and-fades-wait-for-a-device-test.md),
  [0047](0047-the-kept-key-with-no-effect-was-code-18-the-mute-key.md).
  Read 0004, then 0039, which replaced a part of it. Read 0019, then 0047. The rule for a change
  is in [CONTRIBUTING.md](../../CONTRIBUTING.md#testing-with-real-devices).
- **Data from the device and fuzzing:**
  [0005](0005-data-from-the-device-is-untrusted-and-bounded.md),
  [0006](0006-parsers-are-fuzzed.md),
  [0049](0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md),
  [0050](0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md).
  Read 0006, then 0049, then 0050. The steps are in
  [CONTRIBUTING.md](../../CONTRIBUTING.md#fuzzing).
- **Connections:**
  [0007](0007-one-background-task-per-connection.md),
  [0008](0008-every-socket-operation-has-a-time-limit.md),
  [0009](0009-connections-close-cleanly-within-one-second.md),
  [0010](0010-the-caller-owns-reconnects.md),
  [0045](0045-the-companion-connection-follows-the-iphone-remote.md),
  [0046](0046-mrp-follows-the-ios-mediaremoted.md)
- **Logging and privacy:**
  [0011](0011-logs-use-tracing-with-session-spans.md),
  [0012](0012-personal-data-and-secrets-stay-out-of-logs.md) (superseded),
  [0036](0036-personal-data-stays-out-of-logs-and-debug.md)
- **Public API and scope:**
  [0014](0014-apple-tv-picks-the-protocol-per-call.md),
  [0015](0015-errors-are-typed.md),
  [0018](0018-scope-is-a-remote-control-with-a-display.md),
  [0024](0024-the-library-reports-facts-hosts-own-display-policy.md),
  [0040](0040-public-values-are-typed.md),
  [0042](0042-ratv-stays-a-generic-apple-tv-library.md),
  [0052](0052-playing-given-apple-music-songs-is-in-scope.md).
  Read 0018, then 0052, which replaced a part of it.
- **Keys:**
  [0021](0021-a-pressed-key-is-always-released.md) (superseded),
  [0033](0033-a-pressed-key-is-always-released-no-release-without-a-press.md),
  [0047](0047-the-kept-key-with-no-effect-was-code-18-the-mute-key.md)
- **Playback and now playing:**
  [0020](0020-playback-follows-the-apps-command-list.md),
  [0022](0022-now-playing-is-mrp-with-companion-merged.md),
  [0038](0038-a-skip-while-paused-is-a-seek.md),
  [0048](0048-play-pause-can-press-the-key-when-nothing-plays.md).
  For playback, read 0020, then 0038, then 0048. The rules as they are now are in
  [ARCHITECTURE.md](../ARCHITECTURE.md#playback) and in the spec
  [playback-control](../../openspec/specs/playback-control/spec.md).
- **Siri:**
  [0016](0016-siri-uses-companion-first.md),
  [0044](0044-companion-siri-follows-the-iphone-remote.md)
- **Performance:**
  [0025](0025-performance-first-allocations-are-measured.md) (superseded),
  [0037](0037-performance-first-every-allocation-test-checks-the-effect.md)
- **Tests and CI:**
  [0030](0030-every-feature-set-is-checked-in-ci.md) (superseded),
  [0032](0032-tests-wait-for-events-with-one-limit.md),
  [0034](0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md),
  [0035](0035-ci-builds-the-docs-as-docs-rs-does.md)
- **Licenses and releases:**
  [0028](0028-dual-license-mit-or-apache-2-0.md),
  [0029](0029-ship-the-bunatv-license-with-ratv-mrp.md),
  [0031](0031-releases-come-from-tags.md),
  [0043](0043-provenance-is-attested-in-its-own-job.md),
  [0053](0053-the-release-steps-are-in-docs-release-md.md).
  Read 0031, then 0043 and 0053, which each replaced a part of it. The release steps are in [docs/release.md](../release.md).

### By number

The `Status` column uses these forms:

- "Accepted": the whole ADR is in force.
- "Superseded by": the named ADR replaced the whole ADR.
- "Part superseded by": the named ADR replaced a part. The `Supersedes` field of the named ADR
  says which part. The rest is in force.
- "Supersedes" and "supersedes part of": the ADR replaced the named ADR, or a part of it.

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-adopt-openspec.md) | Adopt OpenSpec (`spec-driven-with-adr`) as the spec-driven workflow | Accepted |
| [0002](0002-protocol-crates-are-sans-io.md) | The protocol crates are sans-IO; only `ratv` runs them with Tokio | Accepted |
| [0003](0003-one-crate-per-protocol-layer.md) | One crate per protocol layer, turned on by features | Accepted |
| [0004](0004-bunatv-first-pyatv-second-the-device-decides.md) | Protocol research reads bunatv first, then pyatv; a real device decides | Accepted; part superseded by [0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md) |
| [0005](0005-data-from-the-device-is-untrusted-and-bounded.md) | Data from the device is untrusted; every parser bounds its work and never panics | Accepted |
| [0006](0006-parsers-are-fuzzed.md) | Every parser has a fuzz target | Accepted |
| [0007](0007-one-background-task-per-connection.md) | One background task per connection | Accepted |
| [0008](0008-every-socket-operation-has-a-time-limit.md) | Every socket operation has a time limit | Accepted |
| [0009](0009-connections-close-cleanly-within-one-second.md) | Connections close cleanly within one second | Accepted |
| [0010](0010-the-caller-owns-reconnects.md) | The caller owns reconnects | Accepted |
| [0011](0011-logs-use-tracing-with-session-spans.md) | Logs use tracing with session spans | Accepted |
| [0012](0012-personal-data-and-secrets-stay-out-of-logs.md) | Personal data and secrets stay out of logs | Superseded by [0036](0036-personal-data-stays-out-of-logs-and-debug.md) |
| [0013](0013-mrp-code-is-generated-and-committed.md) | MRP code is generated and committed | Accepted |
| [0014](0014-apple-tv-picks-the-protocol-per-call.md) | `AppleTv` picks the protocol for each call from a fixed table | Accepted |
| [0015](0015-errors-are-typed.md) | Errors are typed; callers never match error text | Accepted |
| [0016](0016-siri-uses-companion-first.md) | Siri uses Companion first, as the iPhone remote does | Accepted |
| [0017](0017-readme-for-users-architecture-for-contributors.md) | The README is for users, ARCHITECTURE.md is for contributors | Superseded by [0051](0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md) |
| [0018](0018-scope-is-a-remote-control-with-a-display.md) | The scope is a remote control with a display | Accepted; part superseded by [0052](0052-playing-given-apple-music-songs-is-in-scope.md) |
| [0019](0019-features-that-fail-on-the-device-are-not-shipped.md) | Features that fail on the device are not shipped | Accepted; part superseded by [0047](0047-the-kept-key-with-no-effect-was-code-18-the-mute-key.md) |
| [0020](0020-playback-follows-the-apps-command-list.md) | Playback follows the app's command list | Accepted; part superseded by [0048](0048-play-pause-can-press-the-key-when-nothing-plays.md) |
| [0021](0021-a-pressed-key-is-always-released.md) | A pressed key is always released | Superseded by [0033](0033-a-pressed-key-is-always-released-no-release-without-a-press.md) |
| [0022](0022-now-playing-is-mrp-with-companion-merged.md) | Now playing is MRP, with Companion merged in | Accepted |
| [0023](0023-tvos-quirks-are-handled-only-with-device-evidence.md) | tvOS quirks are handled only with device evidence | Superseded by [0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md) |
| [0024](0024-the-library-reports-facts-hosts-own-display-policy.md) | The library reports facts; hosts own their display policy | Accepted |
| [0025](0025-performance-first-allocations-are-measured.md) | Performance first; allocations are measured | Superseded by [0037](0037-performance-first-every-allocation-test-checks-the-effect.md) |
| [0026](0026-pure-rust-edition-2024-msrv-1-100.md) | Pure Rust, edition 2024, minimum Rust version 1.100 | Accepted |
| [0027](0027-strict-workspace-lints.md) | Strict workspace lints | Accepted |
| [0028](0028-dual-license-mit-or-apache-2-0.md) | Dual license MIT or Apache-2.0, and allowed dependency licenses | Accepted |
| [0029](0029-ship-the-bunatv-license-with-ratv-mrp.md) | Ship the bunatv license with ratv-mrp | Accepted |
| [0030](0030-every-feature-set-is-checked-in-ci.md) | Every feature set is checked in CI | Superseded by [0034](0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md) |
| [0031](0031-releases-come-from-tags.md) | Releases come from tags; git only until the first release | Accepted; part superseded by [0043](0043-provenance-is-attested-in-its-own-job.md) and [0053](0053-the-release-steps-are-in-docs-release-md.md) |
| [0032](0032-tests-wait-for-events-with-one-limit.md) | Tests wait for events, with one limit | Accepted |
| [0033](0033-a-pressed-key-is-always-released-no-release-without-a-press.md) | A pressed key is always released, and no release without a press | Accepted; supersedes [0021](0021-a-pressed-key-is-always-released.md) |
| [0034](0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md) | Every feature set is checked in CI, discovery sets included | Accepted; supersedes [0030](0030-every-feature-set-is-checked-in-ci.md) |
| [0035](0035-ci-builds-the-docs-as-docs-rs-does.md) | CI builds the docs as docs.rs does | Accepted; part superseded by [0053](0053-the-release-steps-are-in-docs-release-md.md) |
| [0036](0036-personal-data-stays-out-of-logs-and-debug.md) | Personal data and secrets stay out of logs and Debug output | Accepted; supersedes [0012](0012-personal-data-and-secrets-stay-out-of-logs.md) |
| [0037](0037-performance-first-every-allocation-test-checks-the-effect.md) | Performance first; every allocation test checks the effect | Accepted; supersedes [0025](0025-performance-first-allocations-are-measured.md) |
| [0038](0038-a-skip-while-paused-is-a-seek.md) | A skip while paused is sent as a seek | Accepted |
| [0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md) | tvOS quirks are handled only with device evidence, public reports included | Accepted; supersedes [0023](0023-tvos-quirks-are-handled-only-with-device-evidence.md) and part of [0004](0004-bunatv-first-pyatv-second-the-device-decides.md) |
| [0040](0040-public-values-are-typed.md) | Public values are typed; types that can grow are non-exhaustive | Accepted |
| [0041](0041-relative-volume-and-fades-wait-for-a-device-test.md) | Relative volume and fades wait for a device test | Accepted |
| [0042](0042-ratv-stays-a-generic-apple-tv-library.md) | ratv stays a generic Apple TV library | Accepted |
| [0043](0043-provenance-is-attested-in-its-own-job.md) | Provenance is attested in its own job | Accepted; supersedes part of [0031](0031-releases-come-from-tags.md) |
| [0044](0044-companion-siri-follows-the-iphone-remote.md) | Companion Siri follows the iPhone remote, as read from the iOS code | Accepted |
| [0045](0045-the-companion-connection-follows-the-iphone-remote.md) | The Companion connection follows the iPhone remote in every part | Accepted |
| [0046](0046-mrp-follows-the-ios-mediaremoted.md) | MRP follows `mediaremoted` of iOS | Accepted |
| [0047](0047-the-kept-key-with-no-effect-was-code-18-the-mute-key.md) | The kept key with no effect was code 18, the Mute key | Accepted; supersedes part of [0019](0019-features-that-fail-on-the-device-are-not-shipped.md) |
| [0048](0048-play-pause-can-press-the-key-when-nothing-plays.md) | Play/pause can press the key when nothing plays | Accepted; supersedes part of [0020](0020-playback-follows-the-apps-command-list.md) |
| [0049](0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md) | A fuzz target builds what a short run does not find | Accepted; part superseded by [0050](0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md) |
| [0050](0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md) | The reach of a fuzz check is proved with five runs | Accepted; supersedes part of [0049](0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md) |
| [0051](0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md) | The README is for users; device notes and protocol notes have their own files | Accepted; supersedes [0017](0017-readme-for-users-architecture-for-contributors.md) |
| [0052](0052-playing-given-apple-music-songs-is-in-scope.md) | Playing given Apple Music songs is in scope | Accepted; supersedes part of [0018](0018-scope-is-a-remote-control-with-a-display.md) |
| [0053](0053-the-release-steps-are-in-docs-release-md.md) | The release steps are in docs/release.md | Accepted; supersedes part of [0031](0031-releases-come-from-tags.md) and part of [0035](0035-ci-builds-the-docs-as-docs-rs-does.md) |
