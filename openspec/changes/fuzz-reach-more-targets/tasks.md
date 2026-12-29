# Tasks

The change `fuzz-break-check-runs` comes first: its rule (ADR 0050) is used here.

The phases 2 to 6 touch one file each and share no code that changes. They can run in parallel.
Their fuzz builds and runs go one at a time (design.md D7). Phase 7 comes after them.

A fuzz target has no unit tests. The test of each phase is its break checks (design.md D7): for
each place a temporary `panic!` and the proof of ADR 0050, 5 runs of 60 s, each with a new, empty
folder, each fails with the panic, at least 4 in their first 10 s. The panic is removed before
the commit.

## 1. Plan

- [x] 1.1 `quality-gates`: new requirement "More fuzz targets build what a short run does not find"; `openspec validate --changes --strict` passes
- [x] 1.2 ADR review: no new ADR (`adr.md`)
- [x] 1.3 The maintainer approves the plan (2026-12-29)

## 2. `companion` target (`fuzz/fuzz_targets/companion.rs`)

- [x] 2.1 Add the built message of bit 2 as in design.md D2: the frame, byte A, byte B, the key table, the values
- [x] 2.2 Update the first comment of the file: bit 2 and the layout of the built message; `tools/fmt-comments.sh --check` passes
- [x] 2.3 Break checks at the places (a) to (e) of `companion` in design.md D7; the times of the 5 runs of each place go into the commit message
- [x] 2.4 Coverage of a 60 s run: the lines of the `companion` row of design.md "Context" have a count above 0, of `text_input.rs` the lines 112 to 122; the lines reached and the runs per second before and after go into the commit message

## 3. `archive` target (`fuzz/fuzz_targets/archive.rs`)

- [x] 3.1 Add `check_built(data)` as in design.md D6: the shape byte, the two archives with the pick of each member, and the two new checks
- [x] 3.2 Update the first comment of the file: the built read and its input layout; `tools/fmt-comments.sh --check` passes
- [x] 3.3 Break checks at the places (a) and (b) of `archive` in design.md D7; the times of the 5 runs of each place go into the commit message
- [x] 3.4 Coverage of a 60 s run: the lines of the `archive` row of design.md "Context" that are a goal have a count above 0; the lines reached and the runs per second before and after go into the commit message

## 4. `datastream` target (`fuzz/fuzz_targets/datastream.rs`)

- [x] 4.1 Add the built payload of bit 4 as in design.md D3
- [x] 4.2 Update the first comment of the file: bit 4 and the shape byte; "Bits 4 to 7 are not used" names bits 5 to 7; `tools/fmt-comments.sh --check` passes
- [x] 4.3 Break checks at the places (a) to (c) of `datastream` in design.md D7; the times of the 5 runs of each place go into the commit message
- [x] 4.4 Coverage of a 60 s run: the lines 126, 213, 216 to 221, 236, 237 and 255 to 263 of `crates/ratv-airplay/src/datastream.rs` have a count above 0; the lines reached and the runs per second before and after go into the commit message

## 5. `dns` target (`fuzz/fuzz_targets/dns.rs`)

- [x] 5.1 Move the checks to `check(msg)`
- [x] 5.2 Add `built(data)` as in design.md D4 and call `check` for both reads
- [x] 5.3 Update the first comment of the file: the two reads and the input layout; `tools/fmt-comments.sh --check` passes
- [x] 5.4 Break checks at the places (a) to (c) of `dns` in design.md D7; the times of the 5 runs of each place go into the commit message
- [x] 5.5 Coverage of a 60 s run: the lines of the `dns` row of design.md "Context" have a count above 0, but not the lines 355, 360, 428, 439 and 440 of `collector.rs` and 87 to 94 of `dns.rs`, which are not a goal; the lines reached and the runs per second before and after go into the commit message

## 6. `mrp` target (`fuzz/fuzz_targets/mrp.rs`)

- [x] 6.1 Move the frame loop to `check_frames(state, data)`; the target calls it with a new state and the whole input
- [x] 6.2 Add `check_built(data)` as in design.md D5, with the field numbers checked against `crates/ratv-mrp/src/generated.rs`
- [x] 6.3 Update the first comment of the file: the three reads and the input layout of `check_built`; `tools/fmt-comments.sh --check` passes
- [x] 6.4 Break checks at the places (a) to (c) of `mrp` in design.md D7; the times of the 5 runs of each place go into the commit message
- [x] 6.5 Coverage of a 60 s run: the lines 905 and 923 to 944 of `crates/ratv-mrp/src/player.rs` and the lines 1199, 1202 and 1209 to 1211 have a count above 0 (at commit `2634dc5` of design.md "Context" these are 881, 899 to 920, 1175, 1178 and 1185 to 1187); the lines reached and the runs per second before and after go into the commit message

## 7. Checks

- [x] 7.1 No rustdoc: no public item changes
- [x] 7.2 No `CHANGELOG.md` entry: users notice nothing
- [x] 7.3 No test with a real Apple TV: nothing on the wire changes
- [x] 7.4 `cargo fmt --manifest-path fuzz/Cargo.toml --check` and `cargo clippy --locked --manifest-path fuzz/Cargo.toml --all-targets` pass
- [x] 7.5 Each of the five targets passes a 60 s run with a new, empty folder; a fault that a run finds is reported to the maintainer and not hidden
- [x] 7.6 design.md has the layouts as they were built, also where a break check changed one
- [x] 7.7 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate --changes --strict --no-interactive` passes

## Workflow follow-up

- Archive the change after it is on `main`, in its own commit, and run `validate --specs --strict` after it.
