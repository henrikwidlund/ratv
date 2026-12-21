# ADR 0017 — The README is for users, ARCHITECTURE.md is for contributors

|                |                                                                                   |
| -------------- | --------------------------------------------------------------------------------- |
| **Status**     | Accepted                                                                          |
| **Supersedes** | — (none)                                                                          |
| **Date**       | 2026-12-19                                                                        |
| **Deciders**   | `@henrikwidlund`                                                                  |
| **Related**    | [change](../../openspec/changes/archive/2026-12-19-apple-tv-handle-and-siri/), [crates/ratv/README.md](../../crates/ratv/README.md), [docs/ARCHITECTURE.md](../ARCHITECTURE.md), `0c6c2d1`, `0177582`, `34d0e5a`, `a0ebfac`, `c5ab39f` |

## Context

The library has two kinds of readers. Users need to know what the library does, how to pair,
connect and handle errors, and what the Apple TV and its apps do. Contributors also need the
background tasks, the outbox, the connection life cycle, the now playing merge and the log
spans. Before `0c6c2d1`, the README also held the internals; `docs/ARCHITECTURE.md` had only the
diagrams (`34d0e5a`).

The README will also be the page of the crate on crates.io.

## Decision

1. **User docs are in `crates/ratv/README.md`.** It is a real file in the crate, so the packaged
   crate has it. The root `README.md` is a symlink to it. Links that leave `crates/ratv` are full
   URLs (`0177582`).
2. **Internals and diagrams are in `docs/ARCHITECTURE.md`.** The README links to it. The README
   keeps only the facts users need, for example the log span fields.
3. **All docs use simple, American English**: short sentences, common words, no idioms, and
   American spelling (behavior, canceled, color).

Reason: commit `0c6c2d1` ("README keeps user-facing content ... ARCHITECTURE.md gets tasks, the
outbox limit, the connection life cycle, ...") and commit `0177582` ("The README is a real file
in crates/ratv, so that the packaged crate has it").

Reason for diagrams in `docs/ARCHITECTURE.md`: crates.io does not show mermaid diagrams. The
maintainer (2026-11-27): "i understand that crates.io doesn't support mermaid or any other
diagrams, so including this readme there would show the raw tables. would moving it to
docs/ARCHITECTURE.md be a better idea and link to it in the readme?" A second reason, said for
rusty-denon the same evening: "i'm thinking architecture.md is easier to maintain".

Reason for simple American English: this is a decision of the maintainer. Commit `a0ebfac`
("American English") changed names in tests to American spelling.

## Consequences

- Users read a README without internals, and contributors find the internals in one place.
- A change that alters what users see updates the README; a change to internals updates
  `docs/ARCHITECTURE.md`. Some facts appear in both and must match (`c5ab39f` checked each doc
  against the code).
- A diagram for users must be text or a table, not mermaid.
