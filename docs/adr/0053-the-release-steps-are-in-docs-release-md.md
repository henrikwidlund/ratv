# ADR 0053 — The release steps are in docs/release.md

|                |                                                                                   |
| -------------- | --------------------------------------------------------------------------------- |
| **Status**     | Accepted, supersedes part of ADR 0031 and part of ADR 0035                        |
| **Supersedes** | [ADR 0031](0031-releases-come-from-tags.md), only the file that it names for the release steps and the first release; [ADR 0035](0035-ci-builds-the-docs-as-docs-rs-does.md), only the file that it names for the release steps |
| **Date**       | 2027-01-02                                                                        |
| **Deciders**   | `@henrikwidlund`                                                                  |
| **Related**    | [docs/release.md](../release.md), [CONTRIBUTING.md](../../CONTRIBUTING.md), [ADR 0043](0043-provenance-is-attested-in-its-own-job.md), [ADR 0051](0051-the-readme-is-for-users-device-and-protocol-notes-have-their-own-files.md), `release-and-licensing`, OpenSpec change `move-release-steps` |

## Context

The release steps were a section of `CONTRIBUTING.md`: what the tag workflow does, the setup for
the first release, and the steps for each release. Only maintainers do a release. A contributor
who reads `CONTRIBUTING.md` does not need these steps, and they made the file longer.

[ADR 0031](0031-releases-come-from-tags.md) says that the first release is done by hand "as
CONTRIBUTING describes", and its context cites CONTRIBUTING ("Release").
[ADR 0035](0035-ci-builds-the-docs-as-docs-rs-does.md) says that "the release steps in
CONTRIBUTING" build the docs as docs.rs does before a tag. The spec `release-and-licensing` also
named CONTRIBUTING.

## Decision

1. **The release steps are in `docs/release.md`.** The file holds what the tag workflow does, the
   setup for the first release, and the steps for each release. It is for maintainers.
2. **`CONTRIBUTING.md` is about contributions.** It has no release section. Its list "Where to
   find what" links to `docs/release.md`.

**How to read older ADRs.** Where ADR 0031 or ADR 0035 names CONTRIBUTING for the release steps
or for the first release, it means `docs/release.md`. The header tables of ADR 0031 and
[ADR 0043](0043-provenance-is-attested-in-its-own-job.md) link to `CONTRIBUTING.md` for the
release steps; read `docs/release.md` there too. What these ADRs decide about releases does not
change: only the file that holds the steps changes.

Reason: a decision of the maintainer (2027-01-02), for the reasons in the context above.

## Consequences

**Positive**

- `CONTRIBUTING.md` is shorter and holds only what a contributor needs.
- A maintainer finds all release steps in one file.

**Negative / costs**

- Older ADRs and archived changes still name CONTRIBUTING for the release steps. A reader needs
  this ADR to find them.
- A change to `release.yml` or to the release checks must update `docs/release.md`.
