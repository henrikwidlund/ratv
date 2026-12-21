# ADR 0006 — Every parser has a fuzz target

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0005](0005-data-from-the-device-is-untrusted-and-bounded.md), `quality-gates`, `wire-codecs`, `hap-pairing`, `device-discovery`, [change](../../openspec/changes/archive/2026-12-19-codecs-pairing-discovery/), [CONTRIBUTING.md](../../CONTRIBUTING.md) step 5 and "Updating dependencies", [.github/workflows/fuzz.yml](../../.github/workflows/fuzz.yml), `40f0bc1`, `4a57951`, `5975b30`, `78300c3` |

## Context

[ADR 0005](0005-data-from-the-device-is-untrusted-and-bounded.md) says that no input from a device
may make a parser panic, hang or use memory without a bound. Unit tests and property tests check
the inputs that a developer thinks of. Coverage-guided fuzzing finds inputs that nobody thought
of, such as a reference loop or a length near a limit.

Several parsers read a stream: Companion frames, HTTP heads on the AirPlay channel and the
AirPlay data stream. Data from TCP can arrive in pieces of any size, and a split at a place that
changes the result can make a parser give another result than for the message in one piece
(`40f0bc1`).

## Decision

**Each parser of data from a device has a fuzz target in `fuzz/fuzz_targets`, and a change to a
parser needs a fuzz target that calls the changed code.** At the time of this ADR there are twelve
targets: `opack`, `tlv8`, `bplist`, `http`, `companion`, `mrp`, `dns`, `txt`, `credentials`,
`archive`, `datastream` and `hap`. The rule has one known gap at the time of this ADR: the `dns`
target does not call `Device::airplay_features`, `Device::os_version` or `Device::output_uid`
(`crates/ratv-discovery/src/collector.rs`), so the parser of the AirPlay `features` value has no
fuzz target.

**Targets check results, not only the absence of a crash.** The `opack` and `bplist` targets check
that a decoded value encodes to bytes that decode and encode to the same bytes again. The `tlv8`
target only decodes. Stream targets (`companion`, `http`, `datastream`) feed the input in pieces of
changing size and compare the result with a decode in one piece. Targets for limits assert the
limits (`dns`).

**CI runs each target for 60 s once a week** (`.github/workflows/fuzz.yml`, Mondays, time
limit 60 minutes), and builds and lints the fuzz crate on each pull request. A run on each pull
request is not done: it takes too long for each change.

**The fuzz crate is its own workspace with its own lock file**, because cargo-fuzz needs nightly.
`scripts/update-locks.sh` updates both lock files.

Reason: the reasons for the parts are recorded. Feeding in pieces: "data in parts gives the same
result as data in one piece" (`40f0bc1`). The weekly schedule: a run takes too long for each change
(comment in `.github/workflows/fuzz.yml`). The own workspace: the fuzz crate needs nightly and
cargo-fuzz (comment in `fuzz/Cargo.toml`). The lock script: `cargo update` in the root does not
update `fuzz/Cargo.lock`, because `fuzz/` is its own workspace (`4a57951`). The rule for parser
changes is in `CONTRIBUTING.md` (`5975b30`).

Reason (reconstructed): why the project fuzzes at all is not written down. The most likely reason,
based on [ADR 0005](0005-data-from-the-device-is-untrusted-and-bounded.md): fuzzing is the check
that the "never panic, always bounded" rule holds for inputs that tests do not list.

Reason for no corpus from device captures: the maintainer chose on 2026-11-25 not to use captures
from a real device as fuzz seeds; the hand-built bytes in the unit tests are enough.

## Consequences

- A parser change comes with a fuzz target that calls it; a new target also gets a `[[bin]]` entry
  in `fuzz/Cargo.toml`.
- A fault that fuzzing finds shows up in the weekly run, not in the pull request that caused it.
- No corpus is stored, so each weekly run starts with no inputs.
- Fuzzing needs the nightly toolchain and cargo-fuzz. The workflow sets the fuzz target to the
  nightly host, because a musl build of cargo-fuzz defaults to a target that the address sanitizer
  does not support (`78300c3`).
- Some targets copy private constants of the crate they test (for example the `Collector`
  limits in `dns`); a change to such a limit must change the copy too.
