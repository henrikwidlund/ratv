# Architecture Decision Records

An **ADR** records _one_ architectural or engineering decision, its context, and its consequences,
so that the reason for the decision can still be found later. When a future reader asks "why is it
built this way?", the answer is in an ADR, not only in the memory of the people who made it.

These are the project's **durable** decisions. They are outside `openspec/` on purpose: a change is
archived when its work is done, a decision stays. The OpenSpec `spec-driven-with-adr` schema writes
and reviews them here. The design step reads the ADRs that are in force (it follows the
`Supersedes:` links), and the adr step after it records new ones. See
[docs/workflow.md](../workflow.md) and [openspec/README.md](../../openspec/README.md).

## Conventions

- **Path and name:** `docs/adr/NNNN-kebab-title.md`. `NNNN` has leading zeros and goes up by
  one for each new ADR. A number is never used twice, and a file is never renamed after the merge,
  because other files link to it.
- **One decision per record.** If it needs two decisions, it needs two ADRs.
- **Format:** title, a small header table (Status, Supersedes, Date, Deciders, Related), then
  Context / Decision / Consequences.
- **Immutable once accepted.** Do not change what an accepted ADR decides. Record a **new** ADR
  whose `Status` is "accepted, supersedes ADR-NNNN" and whose `Supersedes:` field names the old
  one, and do not change the old file. ADRs are history.
- **Partial supersede.** A new ADR can replace only some parts of an old one. Its `Supersedes:`
  field then names them, for example "ADR NNNN, only item 2". The rest of the old ADR stays in
  force. The new ADR's `Status` then is, for example, "accepted, supersedes part of ADR-NNNN".
- **Keep it short.** An ADR is a short text. If it needs much more than a page, it is probably a
  change, not an ADR.

## Index

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-adopt-openspec.md) | Adopt OpenSpec (`spec-driven-with-adr`) as the spec-driven workflow | Accepted |
| [0002](0002-protocol-crates-are-sans-io.md) | The protocol crates are sans-IO; only `ratv` runs them with Tokio | Accepted |
| [0003](0003-one-crate-per-protocol-layer.md) | One crate per protocol layer, turned on by features | Accepted |
| [0004](0004-bunatv-first-pyatv-second-the-device-decides.md) | Protocol research reads bunatv first, then pyatv; a real device decides | Accepted; device-test consequence and, for a report-only quirk (ADR 0039), "a real device decides" superseded by [0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md) |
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
| [0018](0018-scope-is-a-remote-control-with-a-display.md) | The scope is a remote control with a display | Accepted |
| [0019](0019-features-that-fail-on-the-device-are-not-shipped.md) | Features that fail on the device are not shipped | Accepted; the `Key::PageUp` part superseded by [0047](0047-the-kept-key-with-no-effect-was-code-18-the-mute-key.md) |
| [0020](0020-playback-follows-the-apps-command-list.md) | Playback follows the app's command list | Accepted; item 1 for `play_pause` with nothing playing and the option on superseded by [0048](0048-play-pause-can-press-the-key-when-nothing-plays.md) |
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
| [0031](0031-releases-come-from-tags.md) | Releases come from tags; git only until the first release | Accepted; consequence on the first version superseded by [0043](0043-provenance-is-attested-in-its-own-job.md) |
| [0032](0032-tests-wait-for-events-with-one-limit.md) | Tests wait for events, with one limit | Accepted |
| [0033](0033-a-pressed-key-is-always-released-no-release-without-a-press.md) | A pressed key is always released, and no release without a press | Accepted, supersedes [0021](0021-a-pressed-key-is-always-released.md) |
| [0034](0034-every-feature-set-is-checked-in-ci-discovery-sets-included.md) | Every feature set is checked in CI, discovery sets included | Accepted, supersedes [0030](0030-every-feature-set-is-checked-in-ci.md) |
| [0035](0035-ci-builds-the-docs-as-docs-rs-does.md) | CI builds the docs as docs.rs does | Accepted |
| [0036](0036-personal-data-stays-out-of-logs-and-debug.md) | Personal data and secrets stay out of logs and Debug output | Accepted, supersedes [0012](0012-personal-data-and-secrets-stay-out-of-logs.md) |
| [0037](0037-performance-first-every-allocation-test-checks-the-effect.md) | Performance first; every allocation test checks the effect | Accepted, supersedes [0025](0025-performance-first-allocations-are-measured.md) |
| [0038](0038-a-skip-while-paused-is-a-seek.md) | A skip while paused is sent as a seek | Accepted |
| [0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md) | tvOS quirks are handled only with device evidence, public reports included | Accepted, supersedes [0023](0023-tvos-quirks-are-handled-only-with-device-evidence.md) and part of [0004](0004-bunatv-first-pyatv-second-the-device-decides.md) |
| [0040](0040-public-values-are-typed.md) | Public values are typed; types that can grow are non-exhaustive | Accepted |
| [0041](0041-relative-volume-and-fades-wait-for-a-device-test.md) | Relative volume and fades wait for a device test | Accepted |
| [0042](0042-ratv-stays-a-generic-apple-tv-library.md) | ratv stays a generic Apple TV library | Accepted |
| [0043](0043-provenance-is-attested-in-its-own-job.md) | Provenance is attested in its own job | Accepted, supersedes part of [0031](0031-releases-come-from-tags.md) |
| [0044](0044-companion-siri-follows-the-iphone-remote.md) | Companion Siri follows the iPhone remote, as read from the iOS code | Accepted |
| [0045](0045-the-companion-connection-follows-the-iphone-remote.md) | The Companion connection follows the iPhone remote in every part | Accepted |
| [0046](0046-mrp-follows-the-ios-mediaremoted.md) | MRP follows `mediaremoted` of iOS | Accepted |
| [0047](0047-the-kept-key-with-no-effect-was-code-18-the-mute-key.md) | The kept key with no effect was code 18, the Mute key | Accepted, supersedes part of [0019](0019-features-that-fail-on-the-device-are-not-shipped.md) |
| [0048](0048-play-pause-can-press-the-key-when-nothing-plays.md) | Play/pause can press the key when nothing plays | Accepted, supersedes part of [0020](0020-playback-follows-the-apps-command-list.md) |
| [0049](0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md) | A fuzz target builds what a short run does not find | Accepted; the proof of the reach of a new check superseded by [0050](0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md) |
| [0050](0050-the-reach-of-a-fuzz-check-is-proved-with-five-runs.md) | The reach of a fuzz check is proved with five runs | Accepted, supersedes part of [0049](0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md) |
| [0051](0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md) | The README is for users; device notes and protocol notes have their own files | Accepted, supersedes [0017](0017-readme-for-users-architecture-for-contributors.md) |
