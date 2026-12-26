# Proposal

## Why

ratv does not use Companion text input as the iPhone remote does. A code read of iOS 27.3.1 and
tvOS 27.3.1 on 2026-12-24 found these differences:

- ratv sends `_tiStop` and `_tiStart` for each text call. The iPhone sends `_tiStart` one time
  per connection and `_tiStop` only at the end.
- ratv does not read what the device sends about the text field after the start: the payload
  of `_tiStarted` and every `_tiC` event of the device are dropped. So a caller must ask again
  to see what a person typed on the device.
- ratv replaces text with two `_tiC` events and uses `textToAssert`. The iPhone sends one
  `_tiC` event with `deletionCount` and `insertionText`, and never sets `textToAssert`.
- The `RTITextOperations` of the iPhone has four keys that ratv does not send.
- ratv reads only the text before the cursor. The iPhone also reads the text after the cursor,
  the title of the field and its secure flag.

The Apple TV is built and tested against the iPhone remote. The maintainer decided on 2026-12-24
to follow the iPhone remote in every part of the Companion connection
([ADR 0045](../../../docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md)). This
change does it for text input.

## What Changes

Companion text input, and the close of a dropped `connect` future.

- **A dropped `connect` future stops the device session** (design.md D9). The session counts
  as started once the library reads a valid `_sessionStart` answer within the connect step
  limit. A `connect` future that is dropped after that sends the close messages of the state at
  the drop. A `connect` that reads a `_sessionStart` answer without an error only after the
  connect step limit fails with `Error::Timeout`.

- **One text session per connection.** The `_tiStart` of the connect starts the session. The
  text calls send no `_tiStop`. They send `_tiStart` only while no `_tiStart` was answered in
  time without an error: such a call waits for the `_tiStart` that waits, or sends one.
- **The text events are registered.** The connect sends one `_interest` event for each of
  `_tiStarted`, `_tiStopped` and `_tiC` right before its `_tiStart`, and `close` removes them.
  The device sends these events only after the registration (device probe, tvOS 27.3), and the
  iPhone registers them before its `_tiStart`.
- **The library keeps the state of the focused text field.** It sets the state from the
  `_tiStart` answer and from the `_tiStarted`, `_tiStopped` and `_tiC` events of the device.
  A read answers from this state, with no request.
- **BREAKING** (behavior): `text` returns the whole text of the field, the text before the
  cursor followed by the text after it. At commit `3be1bcb` it returns only the text before the
  cursor.
- New `text_field`: the text before the cursor, the text after it, the title and the secure
  flag, as a `TextField`.
- New `Event::TextInputChanged`: the device changed the text field. The text events carry no
  text.
- **One `_tiC` per change.** `set_text` sends `deletionCount` (the length of the whole kept
  text) and `insertionText`. `clear_text` sends `deletionCount`. `append_text` sends
  `insertionText`. `textToAssert` is not sent.
- New `delete_text(count)`: deletes `count` characters before the cursor. A character is one
  grapheme cluster, what a user sees as one character, as the search field of the Apple TV
  counts it (device probe, tvOS 27.3). The library sends `count` as is and removes the same number of grapheme
  clusters from its kept text.
- Each `_tiC` also has `isExplicitAutoFillInvocation`, `isAutoFillTextOperation` and
  `sourceRevision`. `sourceRevision` has the form of the iPhone: a random value of the process
  in the high 32 bits and a counter in the low 32 bits.
- Kept difference: `inputSourceState`, the fourth key of the iPhone, is not sent. A made-up
  value could switch the keyboard language of the device (design.md D5).
- Text calls can run at the same time.
- A `_tiStart` that a text call sends does not count toward
  `ClientOptions::max_silent_timeouts` when it gets no answer.
- **BREAKING** (`ratv-companion` only): `text_input::session` and `TextSession` are replaced by
  `text_input::payload` and `TextPayload`; `text_input::insert_text` and `clear_text` are
  replaced by `edit_text`.

Non-goals:

- When the connect sends `_tiStart`, and `_tiStop` at close. They belong to the change
  `companion-session-as-iphone-remote`, which is implemented first (design.md, "Order").
- A call for the return key or for a cursor move. What the keyboard of iOS sends for them was
  not read.
- The names of the feature flag path of iOS (`TextInputStart` and others). Release iOS uses the
  legacy names.
- Equal bytes of the keyed archive of `_tiC`. It needs a capture of an iPhone, and none exists.
- MRP text input.

Protocol messages: Companion `_tiStart` (request and answer), the events `_tiStarted`,
`_tiStopped` and `_tiC` of the device, and the `_tiC` event of the library with its archived
`RTITextOperations` and `TIKeyboardOutput`.

Source: a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore, TVRemoteUI,
RemoteTextInput, TextInput) and of tvOS 27.3.1 (AppleTV18,1, build 24K330: rapportd). No capture
of an iPhone exists. The change must be tested on a real Apple TV with tvOS 27.3 or later, and
on the oldest tvOS version at hand (the library is also used with tvOS 26).

One new dependency, approved by the maintainer on 2026-12-25: `unicode-segmentation` (license
MIT OR Apache-2.0), in `ratv` with the feature `companion`, for the grapheme clusters of
`delete_text`.

## Capabilities

### New Capabilities

### Modified Capabilities

- `device-services`: one text session per connection; the kept text state and how each payload
  of the device changes it; `text` returns the whole text; `text_field`; one `_tiC` per change
  and its fields; `delete_text`; text calls at the same time; the bound of the kept text; the
  state after a close.
- `companion-connection`: the new event `TextInputChanged`; a `_tiStart` of a text call does not
  count as a silent timeout; "The close knows whether the text session is started" gets the
  one text session of this change; the connect registers the three text events and `close`
  removes them.
- `apple-tv-handle`: `text_field` and `delete_text` use Companion only.
- `connection-lifecycle`: the close in the background of a failed connect, and of a dropped
  connect future, removes the text event registrations that the connect queued. The session
  counts as started once the library reads a valid `_sessionStart` answer within the connect
  step limit (no error, a readable `_sid`), so a dropped connect future after that sends the
  close messages (design.md D9).
- `error-model`: what a text call that fails with `NoTextField` has sent.
- `logging-and-privacy`: `Debug` of the text types and of the clients shows no text; the text
  events carry no text; the text state is logged only with `sensitive-logs`.

## Impact

- Dependencies: `crates/ratv/Cargo.toml` and `Cargo.lock` (`unicode-segmentation`).
- Code: `crates/ratv-companion/src/text_input.rs`, `crates/ratv-companion/src/message.rs`
  (`Event::TextInputChanged`), `crates/ratv/src/error.rs` (only the rustdoc of
  `Error::is_not_sent`), `crates/ratv/src/companion/client.rs`,
  `crates/ratv/src/companion/mod.rs` and `crates/ratv/src/lib.rs` (the re-export of
  `TextField`), `crates/ratv/src/apple_tv.rs`.
- Tests: the unit tests in the files above, `crates/ratv/tests/companion.rs`,
  `crates/ratv/tests/both.rs`, `crates/ratv/tests/logs.rs`,
  `crates/ratv/tests/support/companion_device.rs` (the fake device sends text events and
  applies `deletionCount`; the new option `session_start` sets the `_sessionStart` answer), `fuzz/fuzz_targets/companion.rs` and
  `fuzz/fuzz_targets/archive.rs`.
- Examples: `crates/ratv/examples/remote.rs` (new commands), and `crates/ratv/examples/probe2.rs`
  (extended for the device trace).
- Docs: rustdoc, `crates/ratv/README.md`, `docs/ARCHITECTURE.md`, `CHANGELOG.md`.
- Callers: code that calls `text` gets the text after the cursor too. Code that calls
  `set_text`, `append_text` or `clear_text` compiles and works as before, with fewer messages.
  Code that uses `ratv_companion::text_input::session`, `insert_text` or `clear_text` does not
  compile.
