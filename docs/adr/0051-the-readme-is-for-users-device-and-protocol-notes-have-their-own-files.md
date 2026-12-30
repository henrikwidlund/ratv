# ADR 0051 — The README is for users; device notes and protocol notes have their own files

|                |                                                                                   |
| -------------- | --------------------------------------------------------------------------------- |
| **Status**     | Accepted, supersedes ADR-0017                                                     |
| **Supersedes** | [ADR 0017](0017-readme-for-users-architecture-for-contributors.md)                |
| **Date**       | 2026-12-30                                                                        |
| **Deciders**   | `@henrikwidlund`                                                                  |
| **Related**    | [crates/ratv/README.md](../../crates/ratv/README.md), [docs/device-notes.md](../device-notes.md), [docs/protocol-notes.md](../protocol-notes.md), [docs/ARCHITECTURE.md](../ARCHITECTURE.md), [ADR 0014](0014-apple-tv-picks-the-protocol-per-call.md), [ADR 0016](0016-siri-uses-companion-first.md), [ADR 0020](0020-playback-follows-the-apps-command-list.md) |

## Context

[ADR 0017](0017-readme-for-users-architecture-for-contributors.md) put all user docs in
`crates/ratv/README.md` and the internals in `docs/ARCHITECTURE.md`. The README also held the
test evidence and the notes on what tvOS and apps do: the sections "Tested", "Not tested",
"Notes about the Apple TV" and "Notes about apps". It also held a list of the differences between
the MRP messages of ratv and those of iOS.

The README grew to about 800 lines. A user found the install and usage parts late: the first
code was at about line 144. The test evidence and the message details are useful, but most users
of the API do not need them to pair, connect and control an Apple TV.

The README is a real file in the crate and will be the page of the crate on crates.io.

## Decision

1. **`crates/ratv/README.md` is for users.** It says what the library does, how to install and
   use it, and the limits that a user meets most. It is a real file in the crate, so the packaged
   crate has it. The root `README.md` is a symlink to it. Links that leave `crates/ratv` are full
   URLs.
2. **`docs/device-notes.md` holds the test evidence and what tvOS and apps do.** It has the
   sections "Tested", "Not tested", "Notes about the Apple TV" and "Notes about apps". Each note
   gives the rule first and the test result after it. The README names the tested models and
   tvOS versions and links to this file.
3. **`docs/protocol-notes.md` holds message details that a user of the API does not need**, for
   example the two forms of Companion media control and the differences between the MRP messages
   of ratv and those of iOS. The README links to it.
4. **Internals and diagrams are in `docs/ARCHITECTURE.md`.** It is for contributors. The README
   links to it. The README keeps only the facts users need, for example the log span fields.
5. **All docs use simple, American English**: short sentences, common words, no idioms, and
   American spelling (behavior, canceled, color).

**How to read older ADRs.** Where an older ADR names the README section "Tested", "Not tested",
"Notes about the Apple TV" or "Notes about apps", it means the section of the same name in
`docs/device-notes.md`. Where an older ADR names a README list of protocol differences, it means
the list in `docs/protocol-notes.md`. Where an older ADR names the README lists of what each
protocol gives, it means the table in the README section "Protocols" and the text below it.

Some older ADRs cite the README with no section name. Where such an ADR says that the README
names a device test result, or what tvOS or an app does (for example ADR 0004, 0019, 0045 and
0047), read `docs/device-notes.md`. Where an older ADR names the README section "What it does"
(ADR 0018), it means the feature list at the top of the README.

Points 4 and 5 are the decision of ADR 0017 with no change. Point 1 keeps the rules of ADR 0017
for the real file, the symlink and the full URLs, and changes what the README holds. The
reasons that ADR 0017 gives for these rules still hold: the packaged crate needs the README as a
real file, crates.io does not show mermaid diagrams, and simple American English is a decision
of the maintainer.

Reason for points 2 and 3: a decision of the maintainer (2026-12-30), for the reasons in the
context above.

## Consequences

**Positive**

- A user reaches install and usage near the top of the README.
- Users read a README without internals, test evidence and message details. Contributors find
  each of these in one place.
- Test evidence has one place, and message details have one place.

**Negative / costs**

- A change that alters what users see updates the README. A change to test evidence or to what
  tvOS or an app does updates `docs/device-notes.md`. A change to the messages updates
  `docs/protocol-notes.md`. A change to internals updates `docs/ARCHITECTURE.md`. Some facts
  appear in more than one file and must match.
- The two notes files are not in the packaged crate. The README reaches them only by full URLs,
  which work when the files are on the `main` branch.
- Older ADRs still name README sections that the README does not have. A reader needs this ADR
  to find them.
- A diagram for users must be text or a table, not mermaid.
