# Design

## Context

Current State Analysis at commit `085a3a2`. The three parsers did not change between `31542d4`
and `085a3a2`.

Measured on macOS on 2026-12-29: `cargo +nightly fuzz run <target> <empty folder> --
-max_total_time=60 -max_len=16384`, then `cargo fuzz coverage` on the kept inputs. A second run
used a test dictionary (`-dict=`) and was measured with the same coverage binary. "Lines" are
lines with a count above zero in `llvm-cov show`. Not checked: the same runs on Linux, where the
weekly job runs.

| Target | Where the plain run stops | Plain run | Run with a dictionary |
|---|---|---|---|
| `bplist` | `decode` returns at the header check (`crates/ratv-codec/src/bplist.rs:401`). 25 million runs, 2 kept inputs. | 4 lines of `bplist.rs` | 20 lines. The header and the trailer checks pass, the offset table check (`:414`) fails, `Reader::value` (`:436`) is never called. |
| `http` | `find` never finds `\r\n\r\n` (`crates/ratv-airplay/src/http.rs:146`). No message is parsed. About 1700 runs per second. | 40 lines of `http.rs` and `channel.rs` | 95 lines of `http.rs`. Not reached: a body that is not complete (`:142`, `:143`, `:192` to `:194`) and `Error::TooLarge` (`:188`). |
| `credentials` | The first key passes one time (`crates/ratv-hap/src/credentials.rs:130`), the second never (`:132`). | 14 lines of `credentials.rs` | 49 lines, the whole parser. The dictionary held two whole keys of 64 hex characters. |

Why the fuzzer does not get in:

- `bplist`: three parts must fit at the same time. The magic is at the start. The trailer is the
  last 32 bytes, so each change of the length moves it. The trailer holds the place and the size
  of the offset table.
- `http`: one marker of 4 bytes stops everything before the first line is read.
- `credentials`: the text needs two parts of exactly 64 hex characters with `:` between them.

The targets today:

- `fuzz/fuzz_targets/bplist.rs:7`: decode, encode, decode, encode, and compare the two encodes.
- `fuzz/fuzz_targets/http.rs:53`: the first byte holds flags. Bit 0 encrypts, bit 1 puts a long
  header line first, bit 2 with bit 0 adds a pass with one changed byte. Bits 3 to 7 are not
  used. Each parsed message is read as an RTSP response and as a password challenge
  (`answer::check`, `:104`).
- `fuzz/fuzz_targets/credentials.rs:7`: parse, write, compare with the input in lower case, parse
  again.

The model is the `mrp` target (`b9c379c`): `check_active` in `fuzz/fuzz_targets/mrp.rs` reads the
input a second way and builds the frame around it.

## Goals / Non-Goals

**Goals:**
- In a 60 s run with no stored corpus, each of the three targets reaches the parser that it is
  for, also its error paths.
- The reach of each new check is proved with a break check.

**Non-Goals:**
- A change to the library code. No public API changes, so the change is not breaking.
- A change to the fuzz workflow, a dictionary or a stored corpus.
- The other targets that reach little: `companion` (text input), `datastream` (the plist
  payload), `dns`, `tlv8` and `txt`. They need their own measurement first.
- The speed of the `http` target (about 1700 runs per second). The cause is not checked.
- The RTSP checks behind a valid plist body (`rtsp::event_port`, `rtsp::data_stream_port`). The
  built message does not build a plist.

## Decisions

### D1: The target builds the input, no dictionary and no seeds

Decided by the maintainer on 2026-12-29 for each of the three targets.

Alternatives:

- A dictionary passed with `-dict=`. Rejected: for `bplist` it does not reach `Reader::value`
  (measured). For `http` it reaches most of the parser, but it needs a workflow change and does
  not reach the paths of a body that is not complete. For `credentials` it only works with whole
  keys in it, which is a seed.
- Seed inputs that are committed. Rejected: needs a new folder and a workflow change. Not
  measured here.

### D2: `bplist`: the target adds the magic, the offset table and the trailer

New function `check_built(data)`. The checks of the target today move to `check(data)`, which
both reads use.

Input of the second read:

| Bytes | Use |
|---|---|
| 0 | Size of an offset; 0 counts as 1 |
| 1 | Size of a reference; 0 counts as 1 |
| 2 | Number of objects `n`, 0 to 255 |
| 3 | Index of the top object, as it is |
| 4 to 11 | 8 offset bytes. Object `i` uses byte `i % 8` |
| rest | The object area |

An input with fewer than 12 bytes is skipped. The
target writes `bplist00`, the object area, the offset table and the trailer, and passes the
result to `check`. The trailer has 32 bytes, as `decode` reads them
(`crates/ratv-codec/src/bplist.rs:404` to `:409`): 6 zero bytes, the size of an offset, the size
of a reference, then three numbers of 8 bytes, big-endian: `n`, the index of the top object and
the true start of the offset table. The table has `n` offsets. An offset is
written with the given size, big-endian. With a
size that is not 1, 2, 4 or 8 no table is written: the decoder refuses such a trailer before it
reads the table.

An offset byte counts from the start of the object area: the target adds 8 for the magic,
modulo 256. So the bytes 248 to 255 give an offset below 8, which is an error of the decoder.

The sizes, `n`, the top index and the offsets are not made valid by the target. So the fuzzer also
reaches the errors of the trailer and of an offset, and it can point two objects at the same
bytes or make a reference loop.

Not built: more than 255 objects, more than 8 object places, an object that starts after byte
247 of the object area, a wrong start of the offset table, a
version digit other than `0` after `bplist0`, an input shorter than 40 bytes. The read of the
input as it is still covers them in a long run.

This layout is the result of the break check (2026-12-29). The first layout had `2 * n` offset
bytes of 16 bits after byte 3, written as they are. With it the panic came after 58 s, not at
all, and after 3.8 s (three runs). Measured cause: a change of `n` moved the offsets and the
object area, so the first reference that resolves needed several fitting changes in one step.
One slow run kept a reference size of 8. With the layout above, 15 runs: the median is 2.3 s,
14 runs are below 10 s, one took 15.4 s. No single cause was found for the slow run. The
maintainer accepted this result on 2026-12-29.

Alternative: build a `Value` from the input and encode it. Rejected: the decoder then only
sees what the encoder writes, so no bad marker, no bad offset and
no loop.

### D3: `http`: bit 3 of the flags builds one message

With bit 3, the bytes after the chunk sizes (and after the three change bytes, which are there
only with bit 0 and bit 2 together) are read as the parts of one message. With no byte left for
the shape, the input is skipped. The built bytes take the place of these bytes. The steps after that
do not change: the long line of bit 1, the encryption of bit 0, the chunk check, the changed byte
of bit 2.

A field is one length byte `L` and then `L % 32` bytes, or fewer at the end of the input. At the
end of the input a field is empty.

The first byte is the shape:

| Bits | Use |
|---|---|
| 0 to 1 | Start line. 0: three fields. 1: `RTSP/1.0` and two fields. 2: `HTTP/1.1` and two fields. 3: `RTSP/1.0 200 OK`. |
| 2 to 3 | Number of header lines, 0 to 3. Each is a field, `: ` and a field. |
| 4 | Adds the header `CSeq: ` with a field as its value. |
| 5 to 6 | Body. 0: no `Content-Length` header. 1: `Content-Length` is the length of the body field. 2: it is that length plus 1 plus the next input byte. 3: its value is a field. |
| 7 | With body 2: adds `MAX_BODY_LEN` to the value, so the parser refuses the message. Else no effect. |

Then come the fields in the order of the wire: the start line, the header lines, the `CSeq`
value, the value of body 3, the extra byte of body 2, the body. The body field is read and
written in each body mode. An extra byte that is missing at the end of the input counts as 0.
The parts of the start line are
joined with one space. Each line ends with `\r\n`, and an empty line ends the head. The input
bytes that are left are put after the body as they are. They can complete a body, start a
second message, or be bytes that are not a message.

The fields are not made valid: a field can hold a space, a line break, a `:` or bytes that are not
UTF-8. So the fuzzer also reaches the errors of the start line, of a header line and of the
`Content-Length` value.

A body in a later chunk is reached without a mode of its own: the chunks are 1 to 64 bytes, so
the head and the body of body 1 often come in different chunks.

Alternative: one input byte stands for one token (`\r\n`, `HTTP/1.1`, `Content-Length: `), a
dictionary inside the target. Less code, but no message is sure to parse, and the maintainer
chose a built message.

### D4: `credentials`: the target writes the input bytes as hex text

New function `check_built(data)`. The checks of the target today move to `check(text)`.

Input of the second read (at least 69 bytes, else it is skipped):

| Bytes | Use |
|---|---|
| 0 | Case mask |
| 1 to 2 | Position of the change, little-endian |
| 3 | Byte of the change: bits 0 to 6 are the character, bit 7 is the way |
| 4 to 35 | Public key of the device |
| 36 to 67 | Secret key of the client |
| 68 | Length of the id of the device, at most the bytes that are left |
| rest | The id of the device, then the id of the client |

The target writes the four parts as hex with `:` between them. The hex character at position `p`
of the text is upper case when bit `p % 8` of the case mask is set.

Two checks:

1. The text must parse. The result must be equal to `Credentials::new` of the same four parts,
   and `to_secret_string` must give the text in lower case. Check 1 does not call `check`.
2. The text is changed with one character: the byte of the change with bit 7 cleared, so the
   text stays ASCII. Bit 7 of that byte picks the way. With bit 7 clear, the character takes
   the place of the character at the position modulo the length of the text. With bit 7 set,
   it is put in before the position modulo the length plus 1, so it can also come after the
   end. The changed text goes to `check`. It can have a bad hex character, a part with a wrong
   length or white space at an end, or it can still be valid. Only the second way gives a
   valid text with a fifth part: a `:` that takes the place of a hex character leaves a part
   with an odd length, and a `:` that is put in at the end or between two bytes of an id does
   not.

### D5: Break checks prove the reach

For each target, a temporary `panic!` at each place of the list below, which only the new read
reaches in a short run, and for each place one 60 s run that must fail. The target is built
first (`cargo +nightly fuzz build <target>`), so the build time does not count. The run
uses the options of the weekly job and a new,
empty folder, not the stored folder `fuzz/corpus/<target>`, which can hold inputs of earlier
runs:

    cargo +nightly fuzz run <target> <new empty folder> -- -max_total_time=60 -max_len=16384

The places:

- `bplist`: where the built bytes decode to a dictionary with at least one entry.
- `http`: where a message of a built input has a body that is not empty. That a body comes in a
  later chunk is not seen by the target; it is checked with the line counts of `http.rs:142`
  and `:143` in the coverage run.
- `credentials`: after check 1, and in `check_built` where the changed text of check 2 parses.

Each break check notes the time from the start of the run to the panic. The panic must come in
the first 10 s, so a slower computer still reaches the check in 60 s.

After the panics are removed, `cargo fuzz coverage` on a 60 s run gives the lines reached for
`bplist.rs`, `http.rs` and `credentials.rs`. The times and the lines reached go into the commit
message of each target.

When a panic comes later than 10 s or not at all, or a line that a task names has the count 0,
the task stays open: the built read is changed until the proof holds, or the work stops and the
maintainer is asked. A task is not made weaker without the maintainer.

The fuzz builds, the runs and the coverage builds go one at a time: they share one build folder.

### D6: The rule is in the spec, in CONTRIBUTING.md and in an ADR

The requirement "The reach of a new fuzz check is proved" holds the rule. `CONTRIBUTING.md` step
5 names it next to the rule for parser changes. ADR 0049 records the decision and the rejected
ways, so a later change does not add a dictionary or seeds without a new decision.

## Risks / Trade-offs

Failure Mode Analysis (the change touches the checks of the wire parsers):

- [A built read hides a path that only input as it is reaches] → Each target keeps the read of
  the input as it is.
- [The `bplist` round trip uses much memory: data objects are borrowed and have no byte budget in
  `decode`, so a small input can point up to 100 000 references at one large data object, and
  `encode` then writes each copy] → `check` skips the encode when the data bytes of the decoded
  value add up to more than 1 MiB. The target counts them with a walk of the value. Whether the
  library needs a budget for data bytes is a question for the maintainer, not part of this
  change.
- [The new reads find a real fault in a parser or in the `bplist` encoder] → That is the purpose.
  The fault is reported to the maintainer and fixed in its own change; this change does not
  weaken a check to make the run pass.
- [The `bplist` target gets slow, because a reference loop makes up to 100 000 values per input]
  → The limits of the decoder bound the work. The break check runs with the same 60 s, so it
  shows when the speed is too low to reach the check.
- [A built message has no valid plist body in a short run] → Named as a non-goal. `rtsp::event_port` and
  `rtsp::data_stream_port` stay at their error paths.
- [A target copies a rule of the format (the trailer layout, the text form of credentials)] → A
  change to the format changes the target too. The break check of the next change shows a copy
  that no longer fits.
- [Results on Linux differ from macOS, and the CI computer is slower] → The reach on Linux is not
  proved by this change: a weekly run that passes does not show it. The 10 s limit of the break
  checks (D5) gives a margin for a slower computer.

## Migration Plan

Verification target: the three fuzz targets, with the break checks of D5 and the coverage run.
No unit test changes, because no library code changes. The fuzz crate is checked with
`cargo fmt --manifest-path fuzz/Cargo.toml --check` and
`cargo clippy --locked --manifest-path fuzz/Cargo.toml --all-targets`. Each of the three targets
runs 60 s with no stored corpus and must pass. Feature sets: the fuzz crate has one.

The three targets are in three files with no shared code, so they can be done in parallel.

Archive the change after it is on `main`.

## Open Questions

None that block the work. For the maintainer, after the change: a byte budget for data objects
in `bplist::decode` (see Risks), and the speed of the `http` target.
