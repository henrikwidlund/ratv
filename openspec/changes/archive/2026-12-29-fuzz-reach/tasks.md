# Tasks

The phases 2, 3 and 4 touch one file each and share no code. They can run in parallel. Their
fuzz builds and runs go one at a time (design.md D5). Phase 5 comes after them.

A fuzz target has no unit tests. The test of each phase is its break check (design.md D5): a
temporary `panic!` that a 60 s run with the command of design.md D5 must reach, in the first
10 s. The panic is removed before the commit.

## 1. Plan

- [x] 1.1 `quality-gates`: new requirements "Fuzz targets build what a short run does not find" and "The reach of a new fuzz check is proved"
- [x] 1.2 `docs/adr/0049-a-fuzz-target-builds-what-a-short-run-does-not-find.md` and its line in `docs/adr/README.md`
- [x] 1.3 The maintainer approves ADR 0049 (2026-12-29)

## 2. `bplist` target (`fuzz/fuzz_targets/bplist.rs`)

- [x] 2.1 Move the checks to `check(data)`; it skips the encode when the data bytes of the value are more than 1 MiB
- [x] 2.2 Add `check_built(data)` as in design.md D2 and call both reads
- [x] 2.3 Update the first comment of the file: the two reads and the input layout
- [x] 2.4 Break check: a panic where the built bytes decode to a dictionary with an entry fails a 60 s run with an empty corpus folder in the first 10 s; the time goes into the commit message; result of 15 runs and the decision of the maintainer: design.md D2
- [x] 2.5 Coverage of a 60 s run: `Reader::value` and each marker arm of `crates/ratv-codec/src/bplist.rs` are reached; the lines reached go into the commit message

## 3. `http` target (`fuzz/fuzz_targets/http.rs`)

- [x] 3.1 Add the built message of bit 3 as in design.md D3
- [x] 3.2 Update the first comment of the file: bit 3, the shape byte and the fields; "The other bits are not used" names bits 4 to 7
- [x] 3.3 Break check: a panic where a message of a built input has a body that is not empty fails a 60 s run with an empty corpus folder in the first 10 s; the time goes into the commit message
- [x] 3.4 Coverage of a 60 s run: the lines 142, 143, 188 and 192 to 194 of `crates/ratv-airplay/src/http.rs` are reached; the lines reached go into the commit message

## 4. `credentials` target (`fuzz/fuzz_targets/credentials.rs`)

- [x] 4.1 Move the checks to `check(text)`
- [x] 4.2 Add `check_built(data)` as in design.md D4 and call both reads
- [x] 4.3 Update the first comment of the file: the two reads and the input layout
- [x] 4.4 Break checks: a panic after check 1, and a panic in `check_built` where the changed text of check 2 parses, each fail a 60 s run with an empty corpus folder in the first 10 s; the times go into the commit message
- [x] 4.5 Coverage of a 60 s run: `from_str` of `crates/ratv-hap/src/credentials.rs` is reached to its end, also the error for a fifth part; the lines reached go into the commit message

## 5. Docs and checks

- [x] 5.1 `CONTRIBUTING.md` step 5: a new fuzz target or check is proved with a temporary panic and a 60 s run with a new, empty corpus folder and `-max_len=16384`, and the run must fail in its first 10 s; the step shows the command
- [x] 5.2 No rustdoc: no public item changes
- [x] 5.3 No `CHANGELOG.md` entry: users notice nothing
- [x] 5.4 No test with a real Apple TV: nothing on the wire changes
- [x] 5.5 `cargo fmt --manifest-path fuzz/Cargo.toml --check` and `cargo clippy --locked --manifest-path fuzz/Cargo.toml --all-targets` pass
- [x] 5.6 Each of the three targets passes a 60 s run with an empty corpus folder; a fault that a run finds is reported to the maintainer and not hidden
- [x] 5.7 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate --changes --strict --no-interactive` passes
