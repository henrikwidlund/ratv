# Tasks

## 1. Code

- [x] 1.1 MRP `Siri`: `gave_up` flag set when kept audio is dropped; `finish` returns `Error::SiriNotRecording` then; with `opus` the encoder is dropped too
- [x] 1.2 `ratv_mrp::try_encode` (checks the length before it writes); `mrp::Client::queue` uses it with 4 MiB and fails with `Error::InvalidArgument(Argument::MessageSize)`; nothing written, no reply registered
- [x] 1.3 `Argument::MessageSize`, `Error::TaskPanicked`; `is_too_large` true for `MessageSize`; `is_transient` false for `TaskPanicked`
- [x] 1.4 `CloseGuard::drop` sets `Error::TaskPanicked` during a panic
- [x] 1.5 Rustdoc: `mrp::Siri::finish` and `push_pcm`, `mrp::Client::send`, `request` and `start_siri`, `ratv::Siri::finish` and `push_pcm`, `ratv_mrp::try_encode` and the crate docs, `Error::is_too_large`, the new variants
- [x] 1.6 Allocations: `crates/ratv-mrp/tests/allocations.rs` `try_encode_into_used_buffer`; no allocation test covers `mrp::Client::queue` itself

## 2. Tests

- [x] 2.1 `crates/ratv/tests/mrp.rs` `siri_not_recording`: `finish` after the send failed gives `SiriNotRecording`; fails without 1.1
- [x] 2.2 `crates/ratv/tests/mrp.rs` `message_too_large`: `send` and `request` over 4 MiB fail with `MessageSize`, `is_too_large` and `is_not_sent`, and the next request is answered; fails without 1.2
- [x] 2.3 `link.rs` `guard_cleans_up_on_panic` (sync) and `task_panic_gives_reason` (spawned task, guard held over an `.await`): the reason is `TaskPanicked`; both fail without 1.4
- [x] 2.4 `error.rs` unit tests: display text, `is_too_large`, `is_transient`, `is_not_sent`
- [x] 2.5 `crates/ratv/tests/mrp.rs` `siri_pcm_not_recording` (feature `opus`): after `push_pcm` gave up with a partial frame left, `finish` fails at once with `SiriNotRecording` and no audio is sent; fails without the encoder drop
- [x] 2.6 `ratv-mrp` `try_encode_limit`: over the limit returns the length and writes nothing; at the limit the bytes equal `encode`

## 3. Docs, release notes and checks

- [x] 3.1 `docs/ARCHITECTURE.md`: the close reason after a panic
- [x] 3.2 `CHANGELOG.md` entries
- [x] 3.3 Run the verification lines of the project context
- [x] 3.4 `npx -y @fission-ai/openspec@2.4.1 validate mrp-send-and-task-errors --strict --no-interactive` passes
