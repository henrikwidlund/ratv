# ADR 0049 — A fuzz target builds what a short run does not find

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-29                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0005](0005-data-from-the-device-is-untrusted-and-bounded.md), [ADR 0006](0006-parsers-are-fuzzed.md), `quality-gates`, change `fuzz-reach`, [.github/workflows/fuzz.yml](../../.github/workflows/fuzz.yml), `b9c379c` |

## Context

[ADR 0006](0006-parsers-are-fuzzed.md) gives each parser a fuzz target, and CI runs each target
for 60 s once a week with no stored corpus. A run that passes says nothing when the fuzzer never
got into the parser.

Measured on 2026-12-29 (macOS, 60 s, no stored corpus):

- `mrp`: no input made an app active, so the checks of the kept messages never ran (`b9c379c`).
- `bplist`: no input had the magic `bplist0`. No value was decoded.
- `http`: no input had the end of a head. No message was parsed.
- `credentials`: no input had two keys of 64 hex characters. No credentials were parsed.

In each case the format needs several parts that fit, or one exact marker, before the first
useful line of the parser runs. The fuzzer does not find them in 60 s from nothing.

Three ways to fix it were compared:

1. The target builds these parts itself from the input bytes.
2. A dictionary of the fuzzer (`-dict=`) with the markers of the format.
3. Seed inputs that are committed and passed to the run.

A test dictionary was measured for the three targets. For `bplist` it did not reach the code
that decodes a value. For `http` it reached most of the parser. For `credentials` it only worked
with two whole keys in it. Seeds were not measured.

## Decision

**When a 60 s run with no stored corpus does not reach a parser, the fuzz target builds the
missing parts of the input itself.** It reads the input a second way and adds what the fuzzer
does not find, for example a header and a trailer, the lines of a message, or the text form of
bytes. Where the parser is still reached with it, a value that the target adds is taken from the
input, so the error paths of the parser stay in reach. The target keeps the read of the
input as it is.

**The reach of a new fuzz check is proved.** A change that adds a fuzz target, or a check to one,
puts a temporary panic at the check. A 60 s run with no stored corpus must fail with that panic in
its first 10 s. The rest of the 60 s is the margin for a slower computer, such as the one of the
weekly run. The panic is not committed.

**No dictionary and no committed seed inputs** are added for this purpose.

Reason: a decision of the maintainer (2026-12-29), for each of the targets `bplist`, `http` and
`credentials`. A built input needs no change to the workflow and can be proved with a break
check. The dictionary was not enough for `bplist` (measured). ADR 0006
already says that no corpus is stored.

## Consequences

**Positive**

- A weekly run that passes means that the parser ran.
- The rule holds for new targets too: the break check shows a check that is never reached.

**Negative / costs**

- More code in the targets. A target that builds a format copies rules of that format, and a
  change to the format must change the target too.
- A built read only makes the forms that its code can make. The read of the input as it is
  covers the rest only in a long run.
- At the time of this ADR the targets `companion`, `datastream`, `dns`, `tlv8` and `txt` also
  reach little in a 60 s run. They are not fixed by the change `fuzz-reach`.
