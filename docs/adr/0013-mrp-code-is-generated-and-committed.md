# ADR 0013 — MRP code is generated and committed

|                |                                                                    |
| -------------- | ------------------------------------------------------------------ |
| **Status**     | Accepted                                                           |
| **Supersedes** | — (none)                                                           |
| **Date**       | 2026-12-19                                                         |
| **Deciders**   | `@henrikwidlund`                                                   |
| **Related**    | [ADR 0004](0004-bunatv-first-pyatv-second-the-device-decides.md), `mrp-connection`, [change](../../openspec/changes/archive/2026-12-19-connections-and-logs/), [tools/proto-gen](../../tools/proto-gen/src/main.rs), [.github/workflows/ci.yml](../../.github/workflows/ci.yml), `aeb79a9`, `cab2307`, `24529ca` |

## Context

MRP has about 200 protobuf message types. They come as `.proto` files from bunatv (ADR 0004),
and they add messages to `ProtocolMessage` with proto2 extensions, which `prost` does not support
(module docs of `tools/proto-gen/src/main.rs`). tvOS adds fields over time (`cab2307`).

## Decision

- `tools/proto-gen` creates `crates/ratv-mrp/src/generated.rs` and `payloads.rs` from the `.proto`
  files in `crates/ratv-mrp/proto`. It is pure Rust (`protox` and `prost-build`), so no `protoc` is
  needed. It moves each extension into `ProtocolMessage` as a normal field with the same number,
  and writes the field number and message type of each payload.
- The generated files are committed. CI runs `cargo run --locked -p proto-gen` and fails when the
  files differ (`.github/workflows/ci.yml`, `aeb79a9`).
- A field that tvOS adds is added to the `.proto` files by hand, with a comment, and the code is
  generated again (`cab2307`). Sonar skips `generated.rs` (`24529ca`).

Reason (reconstructed): no source writes down why the code is committed and not built by a
`build.rs`. The most likely reason: a user build of `ratv-mrp` then needs no code generation step,
no build dependencies and no extra build time, also on small ARM boards; and changes to the
generated code are visible in review.

The CI check is recorded in `aeb79a9`.

Alternatives considered:

- **Generate in `build.rs`.** Rejected (reconstructed): every user build would run the generator
  and pull its dependencies.
- **Write the message types by hand.** Rejected (reconstructed): too many types, and errors are
  easy to make.

## Consequences

**Positive**

- A user build compiles plain Rust; the generator is a workspace tool only.
- CI checks that the committed code is the same as the code made from the `.proto` files.

**Negative / costs**

- A change to a `.proto` file needs a run of `proto-gen` and a commit of the result.
- The generated file is large in diffs.
