# Proposal

## Why

Three error paths give a caller the wrong signal:

- Over MRP, when the device does not record, `Siri::send` fails with `Error::SiriNotRecording`
  and drops the kept audio. A `finish` after that fails with `Error::SiriNoAudio`, so the caller
  sees "no audio was given" instead of "Siri does not record".
- An MRP message from a caller has no size limit. The background task puts all queued messages
  into one data stream message and panics when it is larger than `u32::MAX` bytes. A panic ends
  the connection, and the library must not panic because of caller input.
- When a background task panics, `closed` returns `None`, the same as after `close`. A caller
  cannot tell a bug from a clean close.

## What Changes

- MRP `Siri::finish` fails with `Error::SiriNotRecording` after a send gave up and no audio was
  kept or sent after that.
- `mrp::Client::send` and `request` refuse a message over 4 MiB after encoding with
  `Error::InvalidArgument(Argument::MessageSize)`. Nothing is queued. `is_too_large` is true.
- New `Error::TaskPanicked`: the reason from `closed` when the background task panicked.
- New `Argument::MessageSize`.
- New `ratv_mrp::try_encode`: `encode` with a size limit, checked before anything is written.

Not a breaking change: `Error` and `Argument` are `#[non_exhaustive]`, so the new variants are
additive. The `closed` reason after a panic changes from `None` to `Some(TaskPanicked)`.

Protocol messages: none new. The limit is the size of one encoded MRP `ProtocolMessage` with its
length prefix. The data stream message that carries it adds a header and a plist. So it can be a
little over 4 MiB. 4 MiB is also the largest data stream message that the library reads.

No test with a real Apple TV is needed: no message on the wire changes for a valid call. After a
Siri give-up, `finish` sends no stale part frame and releases at once; that is a failure path,
and the fake device covers it.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `siri-voice-input`: MRP `finish` keeps the not-recording error of a send.
- `mrp-connection`: MRP messages over 4 MiB are refused.
- `connection-lifecycle`: `closed` returns `Error::TaskPanicked` after a panic.
- `error-model`: `Argument::MessageSize`, `is_too_large` for it, and `Error::TaskPanicked`.

## Impact

- Code: `crates/ratv-mrp/src/envelope.rs` (`try_encode`), `crates/ratv-mrp/src/lib.rs` (re-export,
  crate docs), `crates/ratv/src/mrp.rs` (`Siri`, `queue`, rustdoc), `crates/ratv/src/siri.rs`
  (rustdoc), `crates/ratv/src/link.rs` (`CloseGuard`), `crates/ratv/src/error.rs`.
- Tests: `crates/ratv/tests/mrp.rs`, unit tests in `link.rs`, `error.rs` and
  `crates/ratv-mrp/src/envelope.rs`, `crates/ratv-mrp/tests/allocations.rs`.
- Docs: `docs/ARCHITECTURE.md` (the close reason after a panic), `CHANGELOG.md`.
