# Design

## Context

Current State Analysis at commit `88b9248`:

- `companion::Client` (`crates/ratv/src/companion/client.rs:78`) and its `Inner` and `Shared`
  derive `Debug`. `Shared` holds `Mutex<Outbox>`; `Outbox` (`client.rs:226`) derives `Debug`, so
  its `buf: Vec<u8>` of OPACK payloads is printed, also text input.
- `mrp::Client` (`crates/ratv/src/mrp.rs:520`) has the same shape; its `Outbox` (`mrp.rs:573`)
  holds `buf: BytesMut` of encoded messages, also text input and Siri audio.
- `AppleTv` (`crates/ratv/src/apple_tv.rs:384`) derives `Debug` and holds both clients.
- `Account` (`crates/ratv-companion/src/message.rs:493`) and `TextSession`
  (`crates/ratv-companion/src/text_input.rs:16`) derive `Debug`.
- The library never formats these values in its own logs.

## Goals / Non-Goals

**Goals:**
- No message bytes, account data or text input in the `Debug` output of these types.

**Non-Goals:**
- `Debug` of `NowPlaying`, `ratv_mrp` messages and `Envelope`: they hold what plays, not text
  input or account data, and a caller reads them to debug.
- A feature that turns the full `Debug` output back on.

## Decisions

- **Outbox:** a hand-written `Debug` on the two `Outbox` structs. It shows `buf_len`, the number
  of `pending` requests and the flags, and ends with `..`. All types above it keep the derive, so
  the change is small and new fields of `Shared` and `Inner` still show. Alternative: hand-written
  `Debug` on `Client`. Rejected: it hides fields that help to debug, and `AppleTv` would still need
  the same rule.
- **Account and TextSession:** a hand-written `Debug` with the field lengths, e.g.
  `Account { id_len: 6, name_len: 8 }`. The caller reads the fields to see them.
- **No `sensitive-logs` gate:** the feature is about the library's logs. `Debug` is called by the
  caller, who can print the fields. One code path, nothing to test twice.

Public API: no new items, no signature changes. Not a breaking change.

Bounds: none new.

## Risks / Trade-offs

- [A caller relied on `{:?}` of `Account` to show the name] → The fields are public; the
  CHANGELOG names the change.
- [A new field in `Outbox` with content] → The `Debug` impl lists fields by hand, so a new field
  does not show until it is added there.

## Migration Plan

Verification: unit tests `outbox_debug_shows_no_content` in `crates/ratv/src/companion/client.rs`
and `crates/ratv/src/mrp.rs`, `account_debug_shows_lengths_only` in
`crates/ratv-companion/src/message.rs` and `session_debug_shows_lengths_only` in
`crates/ratv-companion/src/text_input.rs`, built with all features and with the feature sets of
the project context. No parser changes, so no fuzz target change. Nothing sent to the device
changes, so no test with a real Apple TV.

## Open Questions

None.
