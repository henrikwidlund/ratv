# Tasks

The phases 2 to 5 touch different files and share no code that changes. They can run in
parallel. Their fuzz builds share one build folder; the runs of different targets may go at the
same time (design.md "Migration Plan"). Phase 6 comes after them.

A fuzz target has no unit tests. The test of each phase is its break checks (design.md D6): for
each place a temporary `panic!` and the proof of ADR 0050, 5 runs of 60 s, each with a new, empty
folder, each fails with the panic, at least 4 in their first 10 s. The panic is removed before
the commit.

## 1. Plan

- [x] 1.1 `quality-gates`: two new requirements; `openspec validate --changes --strict` passes
- [x] 1.2 ADR review: no new ADR (`adr.md`)
- [x] 1.3 The maintainer approves the plan (2026-12-29)

## 2. `challenge` target (`fuzz/fuzz_targets/challenge.rs`)

- [x] 2.1 Move the checks to `check(value)`; add `built(data)` as in design.md D3 and call `check` for both reads
- [x] 2.2 Add the check of the exact mode: the answer holds the realm and the nonce
- [x] 2.3 Update the first comment of the file: the two reads and the input layout; `tools/fmt-comments.sh --check` passes
- [x] 2.4 Break checks at the places (a) to (d) of `challenge` in design.md D6; the times of the 5 runs of each place go into the commit message
- [x] 2.5 Coverage of a 60 s run: the lines 97 to 253 and 283 to 308 of `crates/ratv-airplay/src/rtsp.rs` that have a count region have a count above 0, without `:100` (a status that is not 401; the target always writes 401) and `:286` (a host that is an IPv6 address); the other lines of 97 to 330 are not code of the challenge; the lines reached and the runs per second before and after go into the commit message

## 3. `hap` target (`crates/ratv-hap/src/accessory.rs`, `fuzz/fuzz_targets/hap.rs`)

- [x] 3.1 Add `accessory::verified` as in design.md D2, with its rustdoc
- [x] 3.2 Unit test in `accessory.rs`: a state of `verified` with the key of the device reads the M6 of that device and gives its credentials; a state with another key fails
- [x] 3.3 `CHANGELOG.md` entry for `verified`
- [x] 3.4 The target runs pair-setup up to M4 one time and keeps the device and the key; the mode with bit 2 starts from `verified`
- [x] 3.5 Add bit 3 of the mode as in design.md D2: the real M6, the real pair-verify M2, the state of `verified` for the modes 0 and 1, and the change of one byte
- [x] 3.6 Update the first comment of the file: bit 3, and what is slow now; `tools/fmt-comments.sh --check` passes
- [x] 3.7 Time of one input with bit 2, 200 runs: below 1 ms for each run (33.5 ms at `7268a10`); the value goes into the commit message
- [x] 3.8 Break checks at the places (a) to (h) of `hap` in design.md D6; the times of the 5 runs of each place go into the commit message
- [x] 3.9 Coverage of a 60 s run: the lines 144, 151 and 230 to 252 of `crates/ratv-hap/src/pair_setup.rs` and 75 to 104 and 116 of `crates/ratv-hap/src/pair_verify.rs` have a count above 0; the lines reached and the runs per second before and after go into the commit message
- [x] 3.10 `cargo test --locked -p ratv-hap --all-features` and `cargo clippy --locked -p ratv-hap --all-targets --all-features` pass

## 4. `archive` target (`fuzz/fuzz_targets/archive.rs`)

- [x] 4.1 Move the checks of the now playing event to `check_now_playing(data)`; `mrp_info` returns the now playing value of its first read
- [x] 4.2 Add `check_media(data)` as in design.md D4: the now playing archive and the info dictionary, with the two new checks of the exact mode
- [x] 4.3 `check_built`: the bits 3 to 5 of the shape as in the table of design.md D4, with the expected values
- [x] 4.4 Update the first comment of the file: the new read, its input layout and the bits 3 to 5; `tools/fmt-comments.sh --check` passes
- [x] 4.5 Break checks at the places (a) to (e) of `archive` in design.md D6; the times of the 5 runs of each place go into the commit message
- [x] 4.6 Coverage of a 60 s run: the lines 112 to 183 and 240 to 283 of `crates/ratv-companion/src/now_playing.rs` and 1780 to 1847 of `crates/ratv-mrp/src/player.rs` that have a count region have a count above 0; the lines reached and the runs per second before and after go into the commit message

## 5. `mrp` target (`fuzz/fuzz_targets/mrp.rs`)

First commit, the repeat checks:

- [x] 5.1 `check_frames`: the check "same path, same version" as in design.md D5
- [x] 5.2 Bit 6 of the shape: the client with all fields and the second apply, with the field numbers checked against `crates/ratv-mrp/src/generated.rs`
- [x] 5.3 Update the first comment of the file: bit 6 and the new check; `tools/fmt-comments.sh --check` passes
- [x] 5.4 Break checks at the places (a) and (b) of `mrp` in design.md D6, and the proof with `merge_color` changed back; `crates/ratv-mrp/src/player.rs` is restored and `git diff` shows no change in it; the times go into the commit message

Second commit, the volume frames:

- [x] 5.5 Bit 7 of the shape: the device info frame and the volume frames as in design.md D5, with the field numbers checked against `generated.rs`
- [x] 5.6 Update the first comment of the file: bit 7 and the layout of the frames; `tools/fmt-comments.sh --check` passes
- [x] 5.7 Break checks at the places (c) to (g) of `mrp` in design.md D6; the times of the 5 runs of each place go into the commit message
- [x] 5.8 Coverage of a 60 s run: the lines 86 to 376 of `crates/ratv-mrp/src/volume.rs` that have a count region have a count above 0; a line that stays at 0 is named in the commit message with its reason; the lines reached, the runs per second and the time of `-runs=200` over a kept folder before and after go into the commit message

## 6. Checks

- [x] 6.1 Rustdoc of `accessory::verified` (task 3.1); no other public item changes
- [x] 6.2 No test with a real Apple TV: nothing on the wire changes
- [x] 6.3 `cargo fmt --manifest-path fuzz/Cargo.toml --check` and `cargo clippy --locked --manifest-path fuzz/Cargo.toml --all-targets` pass
- [x] 6.4 The checks of CONTRIBUTING.md for the library change pass
- [x] 6.5 Each of the four targets passes a 60 s run with a new, empty folder; a fault that a run finds is reported to the maintainer and not hidden
- [x] 6.6 design.md has the layouts as they were built, also where a break check changed one
- [x] 6.7 `OPENSPEC_TELEMETRY=0 npx --yes --ignore-scripts @fission-ai/openspec@2.4.1 validate --changes --strict --no-interactive` passes

## Workflow follow-up

- Archive the change after it is on `main`, in its own commit, and run `validate --specs --strict` after it.
