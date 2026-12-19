# ADR 0026 — Pure Rust, edition 2024, minimum Rust version 1.100

|                |                                                                  |
| -------------- | ---------------------------------------------------------------- |
| **Status**     | Accepted                                                         |
| **Supersedes** | — (none)                                                         |
| **Date**       | 2026-12-19                                                       |
| **Deciders**   | `@henrikwidlund`                                                 |
| **Related**    | [ADR 0030](0030-every-feature-set-is-checked-in-ci.md), `build-features-and-platforms`, [change](../../openspec/changes/archive/2026-12-19-build-and-quality/), [README.md](../../README.md), `42ed0d8`, `f444a05`, `8c5fe30`, `723cb4a` |

## Context

The library runs inside apps and drivers on Linux, macOS and Windows, on x64 and arm64, and on
small ARM Linux boards (`aarch64-unknown-linux-gnu`). A host must be able to build it with only
the Rust toolchain and the target. The README ("Supported devices") lists these platforms and
says "No C dependencies". The workspace uses edition 2024 since the first commit (`42ed0d8`). The
minimum Rust version was raised to 1.99 in `f444a05` and to 1.100 in `8c5fe30`; neither commit
gives a reason.

## Decision

- The library crates use only Rust code. No dependency of a library crate builds C code. Test
  and bench dependencies and the fuzz crate may (for example `criterion`, `libfuzzer-sys`).
- Supported platforms: Linux, macOS and Windows on x64 and arm64.
- All crates of the workspace (the seven library crates and `proto-gen`) use edition 2024 and build
  with Rust 1.100 or newer; 1.100 is the one `rust-version`, set in the root `Cargo.toml`. The
  library crates declare it. CI checks the workspace with that version (job `msrv`).
- The fuzz crate is its own workspace. It uses edition 2024, has no `rust-version` and no
  `[lints]`, and its targets run on the nightly toolchain.
- The `embedded` profile (size optimized, stripped) is the build for small targets. CI builds
  `ratv` with it for `aarch64-unknown-linux-gnu`.

Reason (reconstructed): the reason is not written down. The most likely reason, based on the
README and the CI `embedded` job, is that C code makes cross builds for ARM boards and Windows
harder, because each target then needs a C toolchain, and that the minimum Rust version follows
the newest language and library features the code uses.

## Consequences

- A dependency that needs a C compiler or a system library is not accepted for a library crate.
- Cargo ignores the profiles of a dependency. A host that wants the `embedded` build copies the
  profile into its own `Cargo.toml`.
- A raise of `rust-version` is a visible change: CI then checks the new version.
- CI runs the tests on Linux and Windows only. The macOS runners were dropped in `723cb4a`
  because they timed out while waiting for a machine. macOS stays a supported platform, but a
  macOS problem is found only by hand.
