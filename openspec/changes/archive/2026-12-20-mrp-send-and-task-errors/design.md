# Design

## Context

Current State Analysis at commit `027978d`:

- MRP `Siri::send_pending` (`crates/ratv/src/mrp.rs:227`) clears the kept packets at line 231
  and fails with `Error::SiriNotRecording` when more than 1500 are kept. `Siri::finish`
  (`mrp.rs:166`) then sees no kept packet and sample 0, releases Siri and returns
  `Error::SiriNoAudio` (`mrp.rs:176`).
- `Client::queue` (`mrp.rs:864`) encodes each message into the outbox (`mrp.rs:892`) with no
  size check. The task sends all queued bytes as one data stream message (`mrp.rs:1838`).
  `DataStream::send` panics when that is larger than `u32::MAX`
  (`crates/ratv-airplay/src/datastream.rs:93`). The library reads data stream messages up to
  `MAX_MESSAGE_LEN`, 4 MiB (`datastream.rs:30`).
- `CloseGuard` (`crates/ratv/src/link.rs:45`) starts with no reason (`link.rs:56`). The tasks set
  the reason only when they end without a panic. On a panic the guard closes the link with
  `None` (`link.rs:64`).

## Goals / Non-Goals

**Goals:**
- The three errors above give the caller the right signal.

**Non-Goals:**
- A limit for the batch of all queued messages. The outbox limit of 1 MiB is checked where a
  message starts, so a batch is at most about 5 MiB plus releases; no device capture shows a
  device that refuses a large batch.
- A reason for a task that is dropped without a panic, for example when the runtime shuts down.

## Decisions

- **Siri:** a `gave_up` flag in `mrp::Siri`, set where `send_pending` drops the kept audio.
  `finish` returns `SiriNotRecording` instead of `SiriNoAudio` when the flag is set. Audio that is
  kept or sent later takes the normal path, so the flag needs no reset. With feature `opus`, the
  give-up also drops the encoder, so the samples of a frame that is not full yet are dropped
  with the kept packets; the next `push_pcm` makes a new encoder.
- **Size:** a new `ratv_mrp::try_encode` takes a size limit. It computes the length with the
  length prefix before it reserves or writes anything, the same walk that `encode` does, and
  returns that length when it is over the limit. `encode` calls it with no limit. `queue` calls it
  with `datastream::MAX_MESSAGE_LEN` while it holds the outbox lock and fails with
  `Error::InvalidArgument(Argument::MessageSize)` before a reply is registered. So a refused
  message is not copied, and the outbox does not grow. Alternative: a
  new `Error` variant like Companion's `FrameTooLarge`. Rejected: `InvalidArgument` already means
  "a value from the caller is not valid, nothing was sent", and `is_too_large` can name it.
- **Panic:** `CloseGuard::drop` checks `std::thread::panicking()` and then sets the reason
  `Error::TaskPanicked`. Alternative: start with the reason set and clear it on each clean end.
  Rejected: every end path of both tasks would need the clear, and a missed path would report a
  panic after a clean close.
- `TaskPanicked` is not transient: a panic is a bug, and the same data can cause it again.

Public API, additive:

```rust
// ratv-mrp, new:
pub fn try_encode<P: Payload>(
    payload: &P,
    identifier: Option<&str>,
    max: usize,
    out: &mut BytesMut,
) -> Result<(), usize>;

// ratv, new variants:
#[non_exhaustive]
pub enum Argument { /* ... */ MessageSize }

#[non_exhaustive]
pub enum Error { /* ... */ TaskPanicked }
```

```rust
match client.send(&msg).await {
    Err(err) if err.is_too_large() => { /* split or drop the message */ }
    other => other?,
}
```

Bounds: one MRP message from a caller is at most 4 MiB after encoding. Above it the call fails at
once and the connection stays open.

## Risks / Trade-offs

- [A tvOS version accepts or needs a message over 4 MiB] → Messages that ratv builds are small;
  only strings from a caller, such as output UIDs, can reach the limit, and only by misuse. A
  caller gets a clear error.
- [A message over 4 MiB is sent while the outbox is over 1 MiB] → The call fails with
  `Error::QueueFull` first, because that check comes before the encoding. Both errors mean that
  nothing was sent, and a retry gives `MessageSize`.
- [The size check costs time on each send] → One compare of a length that `encode` already
  computed; no allocation. The allocation test `try_encode_into_used_buffer` checks it.
- [A runtime that is dropped while its thread unwinds a panic drops the task while
  `std::thread::panicking` is true] → `closed` then gives `TaskPanicked` although the task did
  not panic. Only code on another thread can see it, and the program is already failing.
- [A caller matched `None` from `closed` as "closed by us"] → After `close` and after a drop the
  reason stays `None`; only a panic changes.

## Migration Plan

Verification: tests against the fake MRP device in `crates/ratv/tests/mrp.rs`
(`message_too_large`, `siri_not_recording`, and `siri_pcm_not_recording` with feature `opus`),
the unit test `try_encode_limit` and the allocation test `try_encode_into_used_buffer` in
`ratv-mrp`, and the unit tests in `crates/ratv/src/link.rs` (`guard_cleans_up_on_panic`,
`task_panic_gives_reason`) and `crates/ratv/src/error.rs`, built with all features. No test with a
real Apple TV: no valid call sends other bytes.
