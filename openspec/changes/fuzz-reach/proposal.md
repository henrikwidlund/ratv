# Proposal

## Why

The weekly fuzz job runs each target for 60 s with no stored corpus. In such a run three targets
do not reach the parser that they are for, and the job still passes:

- `bplist` never finds the magic `bplist0`. No value is decoded.
- `http` never finds the end of a head (`\r\n\r\n`). No message is parsed.
- `credentials` gets one time past the first key and never past the second. No credentials are
  parsed.

So a fault in these parsers does not show in the weekly run. The `mrp` target had the same gap
and is fixed (`b9c379c`): the target builds the parts of the input that a short run does not find.

## What Changes

- The `bplist` target reads each input a second way: the target adds the magic, the offset table
  and the trailer around the input bytes.
- The `http` target gets a flag bit. With it, the target builds one message from the input bytes:
  the start line, the header lines, a `Content-Length` header and the body.
- The `credentials` target reads each input a second way: the target writes the input bytes as
  the hex text of credentials.
- Each target keeps the read of the input as it is.
- New rule: a change that adds a fuzz target, or a check to one, proves that a 60 s run with no
  stored corpus reaches the new check, in the first 10 s of the run.
- ADR 0049 records the decision that a target builds what a short run does not find, with the
  rule that proves it.

Not a breaking change. No change to the library code and no change to the fuzz workflow. Users
notice nothing, so no `CHANGELOG.md` entry.

Protocol messages: none. No test with a real Apple TV: nothing on the wire changes.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `quality-gates`: three fuzz targets build the parts of their input that a short run does not
  find, and the reach of a new fuzz check is proved.

## Impact

- Fuzz crate: `fuzz/fuzz_targets/bplist.rs`, `fuzz/fuzz_targets/http.rs`,
  `fuzz/fuzz_targets/credentials.rs`.
- Docs: `CONTRIBUTING.md` step 5 names the reach rule. New `docs/adr/0049-*.md` and its line in
  `docs/adr/README.md`.
- Specs: `openspec/specs/quality-gates/spec.md` when the change is archived.
- CI: none. The weekly run takes the same time.
- Not in this change: the targets `companion`, `datastream`, `dns`, `tlv8` and `txt`, which also
  reach little (see design.md, "Non-Goals").
