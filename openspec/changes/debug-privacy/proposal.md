# Proposal

## Why

A caller who prints a client, an `AppleTv` handle, an `Account` or a `TextSession` with `{:?}`
puts personal data into their own logs without knowing it:

- `Debug` of `companion::Client`, `mrp::Client` and `AppleTv` shows the bytes in the outbox. These
  can be text that the user types and, over MRP, Siri audio.
- `Debug` of `Account` shows the account id and name. `Debug` of `TextSession` shows the text of
  the focused text field.

The library keeps this data out of its own logs (ADR 0012), but `Debug` output often ends up in
logs and bug reports too.

## What Changes

- `Debug` of the outbox of both clients shows the buffer length, the number of waiting requests
  and the flags. So `Debug` of `companion::Client`, `mrp::Client` and `AppleTv` shows no message
  bytes.
- `Debug` of `ratv_companion::Account` and `ratv_companion::text_input::TextSession` shows the
  lengths of their fields only.
- The rule holds with and without the feature `sensitive-logs`: `Debug` output is not a log.
- New ADR 0036 supersedes ADR 0012, which said that these types show their fields.

Not a breaking change: no signature changes. Only the `Debug` text changes.

Protocol messages: none. Nothing sent to the device changes, so no test with a real Apple TV is
needed.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `logging-and-privacy`: `Debug` of the clients, `AppleTv`, `Account` and `TextSession` shows
  lengths, not content.

## Impact

- Code: `crates/ratv/src/companion/client.rs` and `crates/ratv/src/mrp.rs` (`Outbox`),
  `crates/ratv-companion/src/message.rs` (`Account`), `crates/ratv-companion/src/text_input.rs`
  (`TextSession`).
- Tests: unit tests in the same files.
- Docs: `docs/adr/0036-…` and the ADR index, `README.md` ("Logging"), `CHANGELOG.md`.
