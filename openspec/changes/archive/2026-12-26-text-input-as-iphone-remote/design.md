# Design

## Context

See proposal.md for the reason. This file compares the Companion text input of ratv with the
iPhone remote, and says how each difference is removed.

### Sources and evidence

The iPhone side comes from a code read of iOS 27.3.1 (iPhone17,3, build 24C101): TVRemoteCore
(`TVRCTextInputSession`, `TVRCRapportRemoteTextInputKeyboardImpl`), TVRemoteUI
(`TVRKeyboardView`), RemoteTextInput (`RTIInputSystemSourceSession`, `RTIDataPayload`,
`RTITextOperations`) and TextInput (`TIKeyboardOutput`). The device side comes from a code read
of tvOS 27.3.1 (AppleTV18,1, build 24K330): rapportd (`RPTextInputDaemon`) and UIKit
(`UIKBRTIPartner`). No capture of an iPhone exists.

Two device probes on an Apple TV with tvOS 27.3 checked parts of the plan: step 8 of
`crates/ratv/examples/plan_probe.rs` (2026-12-24) and steps 1 to 3 of
`crates/ratv/examples/probe2.rs` (2026-12-24), each with a search field that had focus before
the connect. What they show:

- `_tiStart` sent again on the same connection, with no `_tiStop`, was answered each time with
  a fresh `_tiD` (six times in the first probe, 4 to 11 ms; eight times in the second, 5 to
  97 ms). A `_tiStart` on the Home screen was
  answered with an empty content: no `_tiD` and no `_tiV`.
- `_tiC` events with `deletionCount`, `insertionText`, both autofill flags false and a
  `sourceRevision` of the form of D5 were applied: insert "ab" (2 to 4 characters),
  `deletionCount` 1 (4 to 3).
- The device sends `_tiC` only after an `_interest` registration of the text event names;
  the plan registers all three, as the iPhone does (D8). Without it, no `_tiC` came while a
  person typed. With it (one event with three names, or three events with one name each), the
  device sent `_tiC` while a person typed (3 events for 2 letters), and `_tiStopped`, then
  `_tiStarted`, when the focus left the field and came back. Each such payload had `_tiV` 1
  and all three parts: `sessionUUID`, `documentState` and `documentTraits` (D8).
- The device sends no `_tiC` back for a `_tiC` of the library (3 s, two runs). The edit was
  applied: it showed on the screen and in the next read.
- In the search field, `deletionCount` counts grapheme clusters, and the device clamps a count
  above the text before the cursor: no error, and nothing else is deleted (D4). The device
  test below found a field that removes less for one count.
- In the first probe, the two answers that were dumped came before its first `_tiC` and had no
  `ackSourceRev`. In the second, after the first `_tiC` of the probe process, every payload had
  `ackSourceRev` with the `sourceRevision` of that first `_tiC`. It kept that value after
  later `_tiC` events, also on later connections.

A third device probe on the same Apple TV (tvOS 27.3, 2026-12-25, steps 8 and 9 of
`crates/ratv/examples/probe2.rs`) ran in a password field of the Settings app and in a search
field. What it shows:

- A person cannot move the cursor in a text field of tvOS: the keyboard of the Apple TV adds
  and removes text only at the end. None of the 30 payloads of the run had
  `contextAfterInput`; each document state with text had only `contextBeforeInput`.
- `deletionCount` with the full length emptied the field ("abcdef", `deletionCount` 6). The
  same count with `insertionText` "XY" in one `_tiC` left "XY".
- The device sent one `_tiC` for each letter that a person typed, each with all three parts
  (5 of 5), and `_tiStopped`, then `_tiStarted` with the new field, when the focus moved from
  one field to another. It sent no `_tiC` back for a `_tiC` of the probe (3 s, six edits).
- A password field sends its text as it is. Its document traits had `prompt` "Password" and
  `title` "Settings".
- No key of the payload is named after the secure flag. The input traits (`tiTraits`, class
  `TITextInputTraits`) have the integers `flags` and `auxFlags`, and the password field also
  had `textContentType` "password" (D6).

The device test of tasks.md 9.1 ran on the same Apple TV (AppleTV18,1, tvOS 27.3, 2026-12-26,
`crates/ratv/examples/text_input_probe.rs`). It used the calls of the library, on one
connection, in the search field of the TV app and in the password dialog of the Settings app.
What it shows:

- The log of the connection: the three text registrations (`_tiStarted`, `_tiStopped`, `_tiC`)
  came right before the one `_tiStart`. No `_tiStop` was sent before the close. The close sent
  seven `_interest` removals, then `_tiStop`, `_touchStop` and `_sessionStop`.
- Search field (`RTIInputDelegateClassName` `UISearchBarTextField`, title "Search Movies and
  Music", `secure` false): after each call the screen showed the text that the library kept.
  The calls were `text`, `text_field`, `set_text`, `append_text`, `delete_text(1)`,
  `clear_text`, and two `append_text` calls with no wait between them ("12" and "34" gave
  "1234"). `delete_text(1)` removed each of these as one character: an emoji (U+1F600), a flag
  emoji, and "e" with U+0301.
- Search field, events: a letter typed on the device gave `Event::TextInputChanged` (two
  `_tiC` events for the one letter), and `text` gave the new text. Leaving the Search screen
  gave `Event::TextInputStopped`, and `text` gave `None`. Opening it again gave
  `Event::TextInputStarted` and the text of the field.
- Password dialog (`RTIInputDelegateClassName` `SwiftUI.TVTextField`, title "Password",
  `secure` true): text of plain letters and digits worked as in the search field (append, set,
  delete 1, clear, two appends with no wait). A typed letter gave one `_tiC`.
- Password dialog, a delete of an emoji or of a combined character: the field removed less
  than the library. After `set_text` with "ok" and U+1F600 and `delete_text(1)`, the field
  showed three characters, not two. When the dialog was opened again, the device sent the text
  "o", "e", U+0301, U+1F1F8, "1234". This is the text that is left when each count of
  `deletionCount` removes one UTF-16 code unit. In the same session, a `_tiC` of the device
  after a typed letter carried "1234a", the text that deletes of whole characters give. So in
  this field the device has two texts that differ after such a delete: the text of the
  keyboard (whole characters) and the text that the field shows and keeps (UTF-16 code units).
  D4 has the details and the decision.
- The device sent no `_tiC` for the edits of the library (13 `_tiC` events sent in the
  password part, none came back), as in the third probe.
- The device applied every edit of the library. Each had the two autofill flags and the
  `sourceRevision` of D5. The parts of the `_tiC` events of the device were not counted again:
  after each typed letter the library read the new text from them, and the third probe has
  the count of the parts.
- Only tvOS 27.3 was tested. No device with an older tvOS was at hand, so it is not known
  whether an older tvOS sends the text events.
- The `_tiStart` answer of the connect had the text "abc" in the search field. At step 1 the
  person saw an empty field, and the first `append_text` of "abc" gave "abc" on the screen.
  No text event came between the connect and step 1. The second run, below, shows that the
  text of the answer was old.

A second run on the same device (tvOS 27.3, 2026-12-26, `text_input_probe` with `recheck`,
search field of the TV app) checked that point:

- The device sends `_tiC` for a letter that a person types on its keyboard and for a letter
  that a person deletes there.
- The text that the device reports for the search field can be old after the Search screen
  is opened again. Seen three times: the `_tiStart` answer of the first run ("abc", the
  screen showed an empty field); the `_tiStarted` event when the Search screen was opened in
  the second run ("1234a", the last text of the first run, while the screen showed an empty
  field; two typed letters and one delete then gave "1234aa" in the `_tiC` events and "a" on
  the screen); and the `_tiStarted` event after `set_text` of "ok" and an emoji,
  `delete_text(1)`, and a leave and a return to the Search screen ("1234a", while the screen
  showed "ok"; the next delete on the device keyboard gave "o" in the `_tiC` event). In the
  first run, one `_tiStarted` event after a return to the Search screen had the text of the
  screen ("1234"). It is not known when the device reports old text.
- After the person deleted all text on the device keyboard, left the Search screen and
  opened it again, the device reported an empty field, as the screen showed.
- `set_text` and `clear_text` gave the right text on the screen also when the kept text was
  old and longer than the text of the field: the device deletes all text before the cursor
  for a count above its length.
- In the search field, `delete_text(1)` after "ok" and an emoji left "ok" on the screen, and
  one delete on the device keyboard then gave "o" in the `_tiC` event.

The maintainer decided on 2026-12-26: the library passes on the text that the device
reports, as the iPhone remote gets it, and the limit is documented (rustdoc of `text` and
`text_field`, README). The library has no other source for the text of a field.

A code read of UIKitCore (tvOS 27.3.1) followed the device test:
`-[UIKBRTIPartner _performKeyboardOutputOperations:]` leads to
`-[_UIKeyboardStateManager performKeyboardOutput:userInfo:]`. It runs one backward delete for
each count of `deletionCount`, and each delete removes one backward deletion cluster
(`_rangeOfBackwardDeletionClusterAtIndex:`), also in a secure `UITextField`. The step that
removes one UTF-16 code unit in the `SwiftUI.TVTextField` was not found.

Each row of the table below has an evidence level:

- `code`: read in the iOS or tvOS code.
- `device (tvOS 27.3, 2026-12-24)`: seen in the device probe.
- `assumed`: not read. The row says what is assumed.

Three facts hold for the whole file:

- Release iOS uses the legacy names (`_tiStart`, `_tiC`) only while the feature flag
  `TVRemoteCore/InputEvents` is off. The flag is not in the feature flag file of iOS 27.3.1, so
  it is assumed to be off. ratv keeps the legacy names.
- The order of the keys inside a message, and the bytes of a keyed archive, cannot be proven
  from code. They need a capture of an iPhone.
- The device sends `_tiStarted`, `_tiStopped` and `_tiC` to each peer that sent `_tiStart`,
  until that peer sends `_tiStop` (code), and only after an `_interest` registration of these
  names (device (tvOS 27.3, 2026-12-24)). The iPhone registers the three names before its
  `_tiStart` (D8).

### Current State Analysis

The behavior is measured against commit `3be1bcb`. The line numbers are those of commit
`88a0fc6`. Short names: `text_input.rs` is
`crates/ratv-companion/src/text_input.rs`, `message.rs` is
`crates/ratv-companion/src/message.rs`, `client.rs` is `crates/ratv/src/companion/client.rs`,
`apple_tv.rs` is `crates/ratv/src/apple_tv.rs`, `companion_device.rs` is
`crates/ratv/tests/support/companion_device.rs`.

Counts today:

- 4 text calls on `companion::Client` (`client.rs:1806` to `client.rs:1828`) and the same 4 on
  `AppleTv` (`apple_tv.rs:1934` to `apple_tv.rs:1956`).
- Each text call sends 2 requests first, `_tiStop` and `_tiStart` (`client.rs:1857`).
  `set_text` then queues 2 `_tiC` events (`client.rs:1838`); `append_text` and `clear_text`
  queue 1.
- The connect sends 1 `_tiStart` (`client.rs:717`). Its answer is only checked for an error
  (`client.rs:738`).
- 1 reader, `text_input::session` (`text_input.rs:37`). It reads 2 values: `sessionUUID` and
  `contextBeforeInput` (`text_input.rs:45`, `text_input.rs:48`).
- 2 builders, `insert_text` (`text_input.rs:89`) and `clear_text` (`text_input.rs:100`), over
  one archive function (`text_input.rs:106`). The archive has 8 objects. `RTITextOperations`
  has `$class` and 2 keys, plus `textToAssert` for a clear (`text_input.rs:122`).
- 2 text events, `Event::TextInputStarted` and `Event::TextInputStopped`, both without data
  (`message.rs:1069`, `message.rs:1110`). A `_tiC` event of the device is logged as an unknown
  event and dropped (`client.rs:2439`).
- The fake device keeps one text (`companion_device.rs:837`), answers `_tiStop` at any time
  (`companion_device.rs:929`), answers `_tiStart` with an archive that has only the session
  UUID and `contextBeforeInput` (`companion_device.rs:453`, `companion_device.rs:1084`), and
  applies `textToAssert` and `insertionText` of a `_tiC` (`companion_device.rs:478`). It sends
  no text events.
- 2 of the 13 fuzz targets call the reader: `companion` (`fuzz/fuzz_targets/companion.rs:92`)
  and `archive` (`fuzz/fuzz_targets/archive.rs:200`).
- With the feature `sensitive-logs`, each received message is logged with its content at
  `trace` (`client.rs:2394`). So a trace of the text events of a device can be taken at
  `3be1bcb`, with no code change.

| # | iPhone | ratv at `3be1bcb` | Evidence | This change |
|---|--------|-------------------|----------|-------------|
| 1 | One `_tiStart` per connection. Never sent again, also not after `_tiStopped` | each text call sends `_tiStop` and `_tiStart` (`client.rs:1857`) | code | one session (D1) |
| 2 | `_tiStop` only when the session ends | before each `_tiStart` of a text call (`client.rs:1857`); not at close | code | no `_tiStop` in text calls (D1); the close is in another change ("Order") |
| 3 | An error answer to `_tiStart` takes the whole connection down | the connect logs it and goes on (`client.rs:738`) | code | kept difference: the connection stays, and the next text call sends `_tiStart` again (D1) |
| 4 | Reads `_tiD` and `_tiV` of the `_tiStart` answer and of each `_tiStarted` and `_tiC` event of the device. A payload is used only with version 1; no `_tiV` counts as 0 | reads `_tiD` of the answer of a text call (`text_input.rs:37`); the events carry nothing (`message.rs:1110`); `_tiC` of the device is dropped | code | state from all (D2); a payload without `_tiV` is read (kept difference, D2) |
| 5 | `_tiStopped` ends the field. No message is sent for it | `Event::TextInputStopped` only | code | the state is "no field" (D2) |
| 6 | Reads `sessionUUID` (16 bytes); `contextBeforeInput` and `contextAfterInput` of the document state; `prompt`, else `title`, of the document traits; the secure flag of the input traits | `sessionUUID` and `contextBeforeInput` (`text_input.rs:45`) | code; the secure flag is a bit of `tiTraits.flags` (D6) | all read (D2, D6) |
| 7 | `RTITextOperations` always has `keyboardOutput`, `targetSessionUUID`, `isExplicitAutoFillInvocation` and `isAutoFillTextOperation`; `sourceRevision` when not 0: a random non-zero 32-bit value of the process in the high half, and a 32-bit counter of the process in the low half, first value 1 (`_RTINextSourceRevision`) | `targetSessionUUID`, `keyboardOutput`, sometimes `textToAssert` (`text_input.rs:122`) | code. The two flags: no code of TVRemoteUI, TVRemoteCore or RemoteTextInput calls their setters, so they keep the value false; UIKit was not searched. device (tvOS 27.3, 2026-12-24): a `_tiC` with the three keys was applied | three keys added (D5) |
| 8 | `inputSourceState` (class `RTIInputSourceState`) with each output of the keyboard of the phone. Not sent on the autofill path, which is the path of row 9 | not sent | code; the real values of its keys are runtime values and were not read | kept difference: not sent (D5) |
| 9 | Replace all text: one `_tiC` with `deletionCount` (the length of the text of the device) and `insertionText` | two `_tiC` events: `textToAssert` "", then `insertionText` (`client.rs:1838`, `text_input.rs:100`) | code | one event (D4) |
| 10 | A deleted character is a `_tiC` with `deletionCount`. The remote code never sets `textToAssert` | no delete call; `clear_text` sends `textToAssert` "" | code; the exact fields of a backspace are assumed | `delete_text`, and `clear_text` with `deletionCount` (D4) |
| 11 | `TIKeyboardOutput` writes only set fields, in the order `deletionCount`, `insertionText`, `forwardDeletionCount` | `insertionText` or none (`text_input.rs:92`) | code | the same order (D5) |
| 12 | Registers `_tiStarted`, `_tiStopped` and `_tiC` with `registerEventID:options:` before `_tiStart`; removes them with `deregisterEventID:` before `_tiStop` (`-[TVRCTextInputSession _invalidate]`) | no registration; the `_interest` of the connect has no `_ti*` name (`client.rs:682`) | code; device (tvOS 27.3, 2026-12-24): without the registration the device sends no text event | registered at connect, removed at close (D8) |

No difference: `_tiC` is an event with `_tiV` 1 and `_tiD`; `$top` has only `textOperations`;
the content of `_tiStart` is an empty dictionary; `targetSessionUUID` is an archived `NSUUID`.

Not read: what the keyboard of iOS puts into `TIKeyboardOutput` for a return key and for a
cursor move; whether `registerEventID:` and `deregisterEventID:` of the iPhone send an
`_interest` event on the wire, and in which order the iPhone removes the three names.

## Goals / Non-Goals

**Goals:**

- The text calls send what the iPhone remote sends: no restart of the session, one `_tiC` per
  change, with the fields of the table.
- The library knows the focused text field from what the device sends, so a read needs no
  request and a host can follow the field with events.
- Every case has one rule: no text field, a payload that cannot be read, two calls at the same
  time, a `_tiStart` without an answer, a closed connection.
- Every kept buffer and every wait has a limit.

**Non-Goals:**

- The non-goals of proposal.md.
- `inputSourceState` in `_tiC` (D5).
- A way to move the cursor or to send a return key.
- A change of the Siri dictation path.

## Order

This is change 4 of the series that follows ADR 0045. It is implemented after these changes
are archived:

1. `companion-session-as-iphone-remote`
2. `keys-as-iphone-remote`
3. `touch-as-iphone-remote`

What this change takes from change 1 and does not repeat:

- When the connect sends `_tiStart`: after the answer to `TVRCSessionStart`. The connect waits
  for the `_tiStart` answer inside the one step deadline that all start messages share. When
  `TVRCSessionStart` has no answer at that deadline, `_tiStart` is queued then and the connect
  returns with no wait for it. An answer that comes after `connect` returned is dropped.
- `_tiStop` in the close sequence: it is sent when the text session is started.
- The rule for "started" at the close, requirement "The close knows whether the text session
  is started": started only when the newest finished `_tiStart` got an answer without an
  error in time; an error answer, no answer, or a `_tiStart` that was not sent means not
  started.

This change adds to it: the task reads the `_tiStart` answers (D1), and the text calls do not
send `_tiStop`. It also modifies that requirement of change 1, in three points:

- After a `_tiStart` was answered in time without an error, no text call sends `_tiStart`. So
  "started" stays until the close, and the cases of change 1 with a failed `_tiStart` of a
  text call after a good connect cannot happen anymore.
- A dropped call future does not stop its `_tiStart`, because the task reads the answer. An
  answer in time gives "started". In change 1 such a drop leaves the state as it was.
- The value "waiting" at the close counts as not started: no `_tiStop` is sent.

The tests of change 1 for the cases that cannot happen anymore are written again from a failed
`_tiStart` of the connect (tasks.md 5.3).

This change also registers the three text events (D8). Change 1 owns the start messages and the
`_interest` events of the connect and of the close. This change adds the requirement "The
connect registers the text events" and modifies these requirements:

- "Connect runs pair verify and then the start requests" (change 1 modifies it): a new
  scenario names the new requirement as the third place of the start messages. Its text stays
  the living text, because that text is near the 500-character limit of `validate --strict`.
- "Each event registration is its own message" (change 1 adds it): the connect registers nine
  names.
- "Close sends the stop messages of the iPhone remote" (change 1 adds it): the three names are
  removed right before the place of `_tiStop`.
- "The registrations are removed in the order of the iPhone remote" (change 1 adds it): the
  list of removed names gets the three names, removed only when the connect queued their
  registration.
- `connection-lifecycle` "A Companion connect that fails at a start request closes in the
  background" (change 1 modifies it): the close in the background removes seven names.
- `connection-lifecycle` "A dropped connect future closes the connection" (no change modifies
  it): it says when the session counts as started, and a dropped connect future sends the close
  messages of the state at the drop (D9). A connect future that is dropped before the text
  registration was queued removes only the four names of change 1.

Not modified, because their text stays true: "The start messages follow the order of the iPhone
remote" (it does not name the text start group), "Touch and text start after the TV remote
session" (the registrations come with `_tiStart`, so a held `TVRCSessionStart` answer holds them
too), and the change-1 `connection-lifecycle` requirements "The session stop skips the outbox
limit", "Drop of the last clone closes in the background" and the `companion-connection`
requirements "The close messages are sent one time" and "A dropped close still stops the
session", which name the removals without a count.

Tests and docs of change 1 that this change makes wrong are updated here: the fake device check
of the six names, the tests of the start order (15 messages), of the six registrations, of the
four removals at close and in the background close, and every other test that counts or
matches start or close messages (change 1 task 7.1: `crates/ratv/tests/companion.rs`,
`crates/ratv/tests/both.rs`, `crates/ratv/tests/logs.rs`) (tasks.md 5.1 and 5.3), and the
rustdoc, `docs/ARCHITECTURE.md` and `CHANGELOG.md` lines about the registered events, the start
and close sequences and the messages that skip the outbox limit, with their count (tasks.md
7.2, 7.3 and 7.4).

The order of the other start and close messages of change 1 does not change.

Requirements that an earlier change also modifies or adds. Task 1.1 writes the deltas of this
change on top of the living specs after the archive of change 1: each MODIFIED requirement is
the living text with only the text input part added, and it keeps every living scenario. A
living scenario whose result this change changes keeps its title, and its WHEN moves to a case
where the result stays true; a new scenario covers the changed case. When the case stays the
same, its THEN gets only the parts of this change instead ("Order of the close messages", "The
device refused the text session", `connection-lifecycle` "A Companion start request fails after
the session started"). "Six registrations at connect" moves to a held `TVRCSessionStart` answer,
and "Four registrations removed" moves to a connect future dropped before the text registration
(D9). Changes 2 and 3 are not archived yet; when they are, the deltas are checked again against
the living specs:

| Capability | Requirement | Also modified by |
|------------|-------------|------------------|
| `companion-connection` | "Events from the device go to a broadcast channel" | none in changes 1 to 3 (change 1 does not modify it); checked again in task 1.1 |
| `companion-connection` | "Only some timeouts count as silent" | change 1 (the stop requests of the close) |
| `companion-connection` | "The close knows whether the text session is started" | change 1 adds it; this change modifies it (see above) |
| `companion-connection` | "Each event registration is its own message" | change 1 adds it; this change modifies it (D8) |
| `companion-connection` | "Close sends the stop messages of the iPhone remote" | change 1 adds it; this change modifies it (D8) |
| `companion-connection` | "The registrations are removed in the order of the iPhone remote" | change 1 adds it; this change modifies it (D8) |
| `connection-lifecycle` | "A Companion connect that fails at a start request closes in the background" | change 1 modifies it; this change modifies it again (D8) |
| `connection-lifecycle` | "A dropped connect future closes the connection" | none in changes 1 to 3; written against the living text (D8, D9) |
| `companion-connection` | "Connect runs pair verify and then the start requests" | change 1 modifies it; this change modifies it again (D8) |
| `apple-tv-handle` | "Some calls use Companion only" | change 3 (`swipe_direction`) |
| `error-model` | "is_not_sent covers only the failing message" | none in changes 1 to 3; checked again in task 1.1 |

No earlier change modifies the four `device-services` text requirements or the
`logging-and-privacy` requirement "Debug of account data and text input shows lengths only".

No later change is needed for this one, and no text here depends on a later change. A later
change that modifies one of these requirements (for example `media-control-as-iphone-remote` for
"Connect runs pair verify and then the start requests") starts from the text of this change.

## Decisions

The maintainer decided on 2026-12-24 to follow the iPhone remote for text input, and answered
these points: the names `delete_text`, `text_field` and `TextField`; `set_text` and
`clear_text` send `deletionCount` with the full length (D4); `text` returns the whole text
(D3); `delete_text(count)` counts grapheme clusters (D4, 2026-12-25); `inputSourceState` is
left out (D5); a dropped `connect` future stops the device session (D9, 2026-12-25).

Choices of this design, not asked. The maintainer did not decide these; each has its reason,
and each can change alone:

1. `text_input::payload` and `TextPayload` replace `session` and `TextSession` (breaking for
   `ratv-companion`). Reason: one reader for the answer and for both events, whose payloads
   can lack parts; `TextSession` has a required UUID (D6).
2. A `_tiStart` of a text call that gets no answer does not count toward
   `max_silent_timeouts`. Reason: one rule for every `_tiStart`, with no state about who waits
   (D1).
3. An `append_text` that would make the kept text larger than `MAX_MESSAGE_LEN` fails with an
   error where `is_too_large` is true. Reason: every buffer needs a bound ("Bounds").
4. An answer to `_tiStart` that comes after its time limit is dropped. Reason: change 1 does
   so for the `_tiStart` of the connect, and its rule for `_tiStop` at close needs it (D1).
5. The new event `Event::TextInputChanged`. Reason: without it a host must poll `text` to
   follow what a person types on the device (D2).
6. A `_tiStart` answer or a `_tiStarted` event with a `_tiV` other than 1 gives "no field".
   Reason: the iPhone makes no session from such a payload; ratv cannot read the field, so
   the writes fail with `NoTextField` and send nothing (D2).

### D1. One text session per connection

The text session of a connection has one of three values:

| Value | Meaning | What a text call does |
|-------|---------|-----------------------|
| waiting | a `_tiStart` was queued, and its time limit has not passed | waits for the answer, at most until that limit |
| started | a `_tiStart` was answered in time and without an error | uses the kept state; sends no request |
| not started | no `_tiStart` was queued, or the last one failed | queues `_tiStart`, sets "waiting", waits |

Rules:

- The `_tiStart` of the connect sets "waiting" until its answer or the connect step limit. Its
  time limit is the one of the connect (change 1). When `connect` returns, the value is
  "started" or "not started". So after the connect, "waiting" comes only from a text call.
- A `_tiStart` of the connect that has no answer at the connect step limit gives "not
  started". It is left in the outbox, as change 1 does and as today; it is not removed. Its
  xid is not kept, so a late answer is dropped as any answer without a request
  (`client.rs:2442`). The same holds when it is queued only at that limit.
- After the first answer in time and without an error, the value is "started" for the rest of
  the connection. `_tiStopped` does not change it: the device keeps the peer in its list until
  `_tiStop`.
- The time limit of a `_tiStart` of a text call is `ClientOptions::timeout` from the time it
  was queued.
- The task reads the answer to the `_tiStart` that waits, in the order in which the messages
  of the device arrive. This is needed for the right state: an answer that a call reads later
  could replace a newer `_tiStarted` or `_tiC` event. At most one `_tiStart` waits. An answer
  that comes after its limit is dropped, as any answer without a request (`client.rs:2442`),
  as change 1 does for the one of the connect. The text events are still read in the value
  "not started": a device that got the `_tiStart` and the registration (D8) sends them.
- At `close`, "waiting" counts as not started: the close sends no `_tiStop`, and the calls
  that wait fail with `Error::Disconnected` when the connection closes.
- Results of the wait. Every text call that waits for one `_tiStart` gets the same result:
  - an answer without an error: "started", and the call goes on with the kept state;
  - an error answer: that error (`Error::Companion`), and "not started";
  - no answer at the limit: `Error::NoAnswer("_tiStart")`, and "not started";
  - the request is still in the outbox at the limit: it is removed, `Error::SendTimeout`, and
    "not started". This is what `send_request` does (`client.rs:863`);
  - the connection closes: `Error::Disconnected`. This differs from `send_request` on purpose,
    which gives `Error::Closed` for a request that is still in the outbox (`client.rs:886`):
    one result for every call that waits needs no extra state, and `is_not_sent` is false,
    which is the safe side.
- A `_tiStart` that cannot be queued (`Error::QueueFull`, or a closed connection) fails only
  the call that tried. The value stays "not started".
- A text call on a closed connection fails with `Error::Closed` before anything else, as
  `turn_on` does (`client.rs:2031`).
- A text call whose future is dropped during the wait changes nothing. The `_tiStart` stays
  queued, and an answer within its limit is used.
- A `_tiStart` of a text call that gets no answer does not count toward
  `max_silent_timeouts`. Reason: the start requests of the connect do not count either, and
  one rule for every `_tiStart` needs no state about who waits. A connection that is dead is
  still found by the other requests and by the write limit.
- The text calls never send `_tiStop`.

Kept difference (table row 3): the iPhone takes the connection down when `_tiStart` gets an
error answer. ratv keeps the connection, because the other parts of the remote still work, and
tries again with the next text call. This is the behavior of today.

How it is built: the state is in `Shared` behind a `Mutex`, as `asleep_at` is
(`client.rs:301`), with a `Notify` for the calls that wait, as `wake` and `dropped` are
(`client.rs:266`). The mutex is never held across an `await`. No new task and no new channel.

- "Waiting" holds the deadline, the xid, the place of the request in the outbox, and a
  generation number that grows with each `_tiStart`. The state also holds the result of the
  last finished generation; `ratv_companion::Error` is `Clone`
  (`crates/ratv-companion/src/error.rs:2`).
- A call that waits remembers its generation. When it wakes, it reads the result of that
  generation, also when a later call has queued a new `_tiStart` since. So every call that
  waits for one `_tiStart` gets the same result, as long as its generation is the last
  finished one.
- A call that wakes so late that a newer generation has finished since starts again from the
  closed check: a closed connection gives `Error::Closed`, "started" lets it go on, "waiting"
  lets it wait for that `_tiStart`, and "not started" lets it queue a `_tiStart`. Each such
  wait has its own limit.
- The outbox keeps the xid of the `_tiStart` that waits next to `pending`, so the `Response`
  branch of `dispatch` finds it under the lock that it takes already (`client.rs:2445`).
  `dispatch` reads the clock only for such an answer, and drops it when the deadline has
  passed. So the rule for a late answer holds also when no call waits.
- The end of "waiting" needs no call that waits. A call that waits ends it at the deadline.
  When every such call was dropped, the next text call sees the passed deadline, removes the
  request from the outbox if it is still there, treats the value as "not started" and queues
  a new `_tiStart`. Until then the kept xid is of no use, because `dispatch` drops its answer.
- Lock order: the text state first, then the outbox. `dispatch` releases the outbox lock
  before it takes the text state lock.
- The close reads whether the text session is started from a flag that the outbox keeps, not
  from the text state: it holds the outbox lock when it queues the close messages, and takes no
  text state lock under it, so the lock order is kept. The task sets this flag when it sets the
  session value, while it holds the text state lock, and takes the outbox lock for it.

Alternatives:

- Restart the session for each call, as today. Rejected by the maintainer (2026-12-24).
- Never send `_tiStart` again after the connect. Rejected: on a device that answers the first
  `_tiStart` late or not at all, text input would be dead until the next connect.
- Use an answer that comes after its limit. Rejected: change 1 drops such an answer of the
  connect, and one rule for every `_tiStart` is simpler. The next text call starts the session.
- Let the text call read the answer with `request` (`client.rs:830`). Rejected: the answer
  would be applied out of order with the events (see above), and a dropped call would lose it.

### D2. The library keeps the state of the focused text field

The kept state is one of: **no field**, **one field** (a `TextField` and its 16-byte session
UUID), **not readable** (with the name of the field that failed).

The task sets it. One table has every case. The rows are checked from top to bottom, and the
first row that matches wins. "Parts" are the three parts of a payload: the session UUID, the
document state (both texts), the document traits (title and secure flag).

| Message of the device | Payload | State after | Event for `events()` |
|-----------------------|---------|-------------|----------------------|
| `_tiStart` answer after its time limit | — | not changed | none |
| `_tiStart` answer, error | — | not changed | none |
| `_tiStart` answer or `_tiStarted` | no `_tiD` of the data type | no field | none for the answer; `TextInputStarted` for the event |
| the same | has `_tiD`, and `_tiV` is an integer other than 1 | no field | the same |
| the same | `_tiD` is not a binary plist | not readable (`_tiD`) | the same |
| the same | no session UUID of 16 bytes | not readable (`sessionUUID`) | the same |
| the same | readable | one field, from the payload alone; a missing text is empty, a missing title or flag is `None` | the same |
| `_tiStopped` | — | no field | `TextInputStopped` |
| `_tiC` | no `_tiD` of the data type | not changed | none |
| `_tiC` | has `_tiD`, and `_tiV` is an integer other than 1 | not changed | `TextInputChanged` |
| `_tiC` | `_tiD` is not a binary plist | not readable (`_tiD`) | `TextInputChanged` |
| `_tiC` | readable, and a field is kept | each part of the payload replaces the kept part; the others stay | `TextInputChanged` |
| `_tiC` | readable, no field is kept, with a session UUID | one field, from the payload alone | `TextInputChanged` |
| `_tiC` | readable, no field is kept, without a session UUID | not changed | `TextInputChanged` |
| the connection closes | — | dropped | none |

Rules behind the table:

- "No field is kept" means the state is "no field" or "not readable".
- A session UUID that is not 16 bytes counts as missing. A `_tiV` that is not an integer
  counts as missing.
- A document state without `contextAfterInput` gives an empty text after the cursor; it does
  not keep the old one. The same holds for `contextBeforeInput`.
- A `_tiC` payload with another session UUID than the kept one is not a special case: the
  UUID is replaced, as the other parts are.
- A `_tiC` with another `_tiV` changes nothing, as on the iPhone, which uses a payload only
  with version 1. A `_tiStart` answer or a `_tiStarted` event with another `_tiV` is a new
  field that cannot be read, so the old field must not stay: "no field".
- The version row comes before the plist row: a `_tiD` with another `_tiV` is not decoded,
  so it cannot give "not readable".
- A payload without `_tiV` is read. Kept difference: the iPhone would not use it. Reason: ratv
  reads such answers today, and it is not known whether older tvOS versions send `_tiV`. Every
  `_tiStart` answer with a `_tiD` in the device probe had `_tiV` 1.
- A `_tiStart` answer with no field has no `_tiD` (device (tvOS 27.3, 2026-12-24): Home
  screen), so it gives "no field".
- Each event is sent after the state was set, so a receiver that calls `text` after the event
  sees the new state.
- Why `_tiC` replaces parts and `_tiStarted` does not: `_tiStarted` is a new field, and the
  title of the field before must not stay. A `_tiC` is a change of the same field, and the
  iPhone merges it into its state. The `_tiC` events of the device in the second probe had all
  three parts; the rules hold also for a `_tiC` with fewer parts.
- While the state is "not readable", every text call fails with
  `Error::Companion(InvalidField(name))` and sends nothing, as a text call does today for the
  answer it read (`client.rs:1863`).

**Own changes.** A text call that queued a `_tiC` applies the same change to the kept state
at once (D4). So two calls in a row see the right length. A payload of the device always
replaces what the library put there: the device is the source of the state.

The device sends no `_tiC` back for a `_tiC` of the library (device (tvOS 27.3, 2026-12-24),
3 s, two runs). So after an own change the kept state is what the library computed, until the
device sends a payload for another reason (a person types, or the focus changes). This fits
the plan: the library does not wait for an answer to a `_tiC`. For `append_text`, `set_text`
and `clear_text` the computed text is exact. For `delete_text` the library removes grapheme
clusters, as the device does in the search field. In the password dialog of the Settings app
the field removes less for an emoji or a combined character, and the kept text then differs
from the field (D4).

**Known limit.** The device sends a `_tiC` when a person types, and none for an own change. So
the kept state after an own change is exact, unless a person types on the device while a text
call runs. Then a payload of the device that was made before the device handled the own change
can replace the kept state without that change. The kept state stays wrong until the next
payload of the device, and a `set_text` in that time sends a `deletionCount` that is too small
or too large. No rule is planned for it. The document state has `ackSourceRev`, but in the
second device probe its value stayed at the first `sourceRevision` of the process and did not
follow later own changes ("Sources and evidence"), so a rule that uses it does not help here.
The iPhone has an accept rule of this kind in its code
(`-[RTIInputSystemSession shouldAcceptTextFromClientDocumentState:]`, D5); the code that calls
it was not read.

**Close.** The state is dropped when the connection closes, because it can hold a password.
After that every text call of `companion::Client` fails with `Error::Closed` (D1).

### D3. Reads answer from the kept state

- `text` returns the whole text of the field: the text before the cursor followed by the text
  after it (decided by the maintainer). `None` when no field has focus.
- New `text_field` returns the `TextField`: `text_before`, `text_after`, `title`, `secure`.
- Both first need a started session (D1), so the first read on a device that has not answered
  `_tiStart` yet waits for that answer. After that a read sends nothing and does not wait.
- Both fail while the state is "not readable" (D2).

This is a behavior change of `text` that callers notice: with the cursor in the middle, the
result has more text than at `3be1bcb`. `CHANGELOG.md` marks it **BREAKING**.

### D4. Each change is one `_tiC`

Each write call does these steps as one step, under the lock of the text state, with no
`await` inside: check the state, build the event from the kept field, queue it
(`queue_event`, `client.rs:947`), apply the change to the kept field. So calls at the same
time are safe, and the events leave in the order of the state changes.

Device facts (tvOS 27.3, 2026-12-24, search field):

- `deletionCount` counts grapheme clusters, what a user sees as one character. A count of 1
  deleted each of these whole: an emoji of one Unicode scalar value (two UTF-16 code units),
  "e" with U+0301 (two scalar values, two code units), and the flag U+1F1F8 U+1F1EA (two
  scalar values, four code units).
- The device clamps the count: `deletionCount` 10 with "ab" before the cursor deleted "ab",
  nothing else, with no error.
- So a count in UTF-16 code units, which is never smaller than the count in grapheme clusters,
  deletes the whole text before the cursor. A clear of a text of three letters with `deletionCount` 3 emptied the
  field.

The maintainer decided on 2026-12-25: `delete_text(count)` counts grapheme clusters, as the
device does, and the library gets the dependency `unicode-segmentation` for it. `set_text` and
`clear_text` count in UTF-16 code units, which the clamp makes safe.

Device test (tvOS 27.3, 2026-12-26) and code read of UIKitCore (tvOS 27.3.1), see "Sources and
evidence":

- Search field of the TV app (`UISearchBarTextField`): `delete_text(1)` removed one grapheme
  cluster each time (an emoji, a flag emoji, "e" with U+0301). The kept text and the screen
  agreed after every call.
- Password dialog of the Settings app (`SwiftUI.TVTextField`, secure): for plain letters and
  digits the kept text and the field agreed. For an emoji or a combined character, one count
  of `deletionCount` removed one UTF-16 code unit from the text that the field shows and
  keeps. The keyboard of the device removed a whole character from its own text, and the
  `_tiC` events of the device carry that text.
- What follows in that field: after such a delete the kept text is shorter than the text of
  the field. The `deletionCount` of the next `set_text` or `clear_text` is then too small, and
  the rest stays in the field. In the device test the "o" of an earlier text stayed this way.
  The kept text is right again when the device sends the field anew (`_tiStarted` after the
  dialog was left and opened again).
- UIKit deletes one backward deletion cluster for each count, also in a secure `UITextField`.
  The step that removes one code unit was not found. It is assumed, not proven, that it
  belongs to the SwiftUI field and not to the secure flag. A SwiftUI field that is not secure
  and a secure field that is not SwiftUI were not tested.

The maintainer decided on 2026-12-26: the library keeps sending `count` as given, with no
conversion, and the limit is documented (rustdoc of `delete_text`, README, CHANGELOG).
Reason: the iPhone remote sends the same counts, so it meets the same behavior of tvOS; the
library follows the iPhone remote (ADR 0045); and the library cannot know which unit a field
uses.

Units:

- `set_text` and `clear_text`: `deletionCount` is the length of the kept text in UTF-16 code
  units, as the iPhone sends the length of the text (table row 9). It is never smaller than
  the number of grapheme clusters, so the device deletes the whole text before the cursor.
- `delete_text(count)`: `deletionCount` is `count` as given. The device deletes `count`
  grapheme clusters before the cursor, or all of them when there are fewer. The password
  dialog of the Settings app removes less for an emoji or a combined character (device test,
  above).
- A grapheme cluster is an extended grapheme cluster of Unicode UAX #29, as
  `unicode-segmentation` finds it (`UnicodeSegmentation::graphemes(text, true)`).

| Call | No field | Event | Kept field after |
|------|----------|-------|------------------|
| `append_text(text)` | `NoTextField` | `insertionText`; nothing for an empty text | `text` is added to the text before the cursor |
| `set_text(text)` | `NoTextField` | `deletionCount` = length before + after the cursor, and `insertionText`; each is left out when 0 or empty | new text before the cursor, none after it |
| `clear_text()` | `NoTextField` | `deletionCount` = length before + after the cursor; nothing for an empty field | no text |
| `delete_text(count)` | `NoTextField` | `deletionCount` = `count`; nothing for 0 or for no text before the cursor | the last `count` grapheme clusters before the cursor are removed, or all of them when there are fewer |

Rules:

- The field check comes first: a call without a text field fails with `Error::NoTextField`,
  also when it would send nothing (`append_text("")`, `delete_text(0)`). This is the order of
  today (`client.rs:1833`).
- A call that would send neither a count nor a text sends nothing and returns `Ok`. It does
  not use a `sourceRevision` value. A call whose event cannot be queued has used one: the
  counter of the process is atomic and is not moved back. A gap does no harm: the receiver
  stores the last value that is not 0 and does not compare it
  (`-[RTIInputSystemClient _recordSeenSourceRevision:]`, iOS code; tvOS is assumed to do the
  same).
- A call that cannot queue its event fails with the error of the queue (`Error::QueueFull`,
  an error where `is_too_large` is true, `Error::Closed`). Nothing is sent and the kept field
  does not change.
- The device does not answer a `_tiC`. `Ok` means that the event was queued, as today.
- `delete_text(count)`: `count` is a number of grapheme clusters. "e" with U+0301, an emoji of
  one scalar value and a flag of two scalar values are each one. The library sends `count` as
  is; the device clamps it. A count above the number of grapheme clusters before the cursor
  deletes all of them. The call never deletes text after the cursor.
- The kept text after `delete_text` is computed by one private function
  (`fn remove_last_graphemes(text: &mut String, count: u32)`): it walks the grapheme clusters
  of the text before the cursor from the end (`grapheme_indices(true).rev()`), finds the byte
  offset of the first one to remove, and truncates the string there. No allocation.
- `set_text` and `clear_text` send the full length in `deletionCount`, as the iPhone does
  (table row 9; decided by the maintainer). `deletionCount` deletes before the cursor, so with
  the cursor in the middle the text after it may stay on the device. The device probe of
  2026-12-25 could not make this case: a person cannot move the cursor on tvOS, and no payload
  had text after the cursor. With the cursor at the end, the full length emptied the field. So
  `forwardDeletionCount` is not sent. The rule for a payload with text after the cursor stays
  (the count covers both parts), and only the fake device tests it. What would change if a
  device ever shows that text after the cursor stays:
  - If text after the cursor stays: `set_text` and `clear_text` send `deletionCount` with the
    length before the cursor and `forwardDeletionCount` with the length after it, as a named
    difference from the iPhone. Then these parts change, and no others: a new field
    `forward_delete` of `TextEdit` and its key in `edit_text` (D5); the requirement "The delete
    count of set_text and clear_text covers the whole field" and its scenarios in the
    `device-services` delta; the `Debug` form of `TextEdit` and its scenario "Debug of a text
    edit" in the `logging-and-privacy` delta; the unit tests of tasks.md 2.2; the fake device
    (tasks.md 4.4); the tests of tasks.md 6.3; the kept differences in adr.md.
- `textToAssert` is not sent.

### D5. The archive of a text operation

`edit_text` builds one archive form for all four calls:

- `RTITextOperations`, keys in the order of the iOS encoder: `keyboardOutput`,
  `targetSessionUUID`, `isExplicitAutoFillInvocation` false, `isAutoFillTextOperation` false,
  `sourceRevision`.
- `TIKeyboardOutput`: `deletionCount` when not 0, then `insertionText` when not empty.
- `_tiV` 1 and the `$top` key `textOperations` stay as they are.

**`sourceRevision` has the form of the iPhone.** What the code of RemoteTextInput (iOS
27.3.1) shows:

- `_RTINextSourceRevision` returns `epoch | counter`. The epoch is `arc4random()`, asked again
  until it is not 0, shifted left by 32 bits, and set one time per process. The counter is 32
  bits wide and one per process, behind a lock. It gets 1 added before each use, so the first
  low half is 1. The add is a 32-bit add with no check: after `0xFFFF_FFFF` the low half is 0.
- `-[RTIInputSystemSession stampOutgoingTextOperations:]` puts this value into the outgoing
  operations.
- `_RTIClientHasSeenSourceRevision` compares two values: when the high halves differ, or one
  value is 0, the answer is "seen"; else the low halves are compared. So the value must not
  be 0, and the low halves only need to grow. Its only caller in the code that was read is
  `-[RTIInputSystemSession shouldAcceptTextFromClientDocumentState:]`, on the side that
  sends: it compares the last value that the session stamped with the acknowledged revision
  (`ackSourceRev`) of a document state from the other side.
- The side that receives does not compare. `-[RTIInputSystemClient
  _recordSeenSourceRevision:]` stores the value when it is not 0, and
  `_acknowledgeSourceRevisionOnDocumentState:` puts the stored value into a document state.

ratv does the same:

- The epoch is one static of the process: 32 random bits from `rng::u32()`
  (`crates/ratv/src/rng.rs:13`, the random source that `ratv` has already; no other dependency;
  it panics if the source of the operating system fails, as in the connect), asked again
  until not 0, set on first use. The counter is one static `AtomicU32` of the
  process; a `_tiC` takes `fetch_add(1) + 1` with a wrapping add, so the first low half is 1
  and after `0xFFFF_FFFF` it is 0, as the iOS code does. No allocation.
- All connections of a process share the epoch and the counter, as on the iPhone.
- The value is taken under the lock of the text state, right before the event is queued, so
  on one connection the values are in the order of the events. The take is one private
  function that gets the epoch and the counter as arguments
  (`fn next_revision(epoch: u32, counter: &AtomicU32) -> i64`); the text calls pass the two
  statics, and a unit test passes its own counter.
- The type is `i64`, the type of the archive (`ratv_codec::bplist::Value::Int`). The value is
  `((epoch as u64) << 32 | counter as u64) as i64`: the bits are kept. An epoch with the top
  bit set gives a negative number, as on the iPhone, where the key is a signed 64-bit integer.
- `edit_text` writes `sourceRevision` as given, and leaves the key out when `revision` is 0, as
  the iOS encoder does. ratv never passes 0, because the epoch is not 0.

The device probe showed that tvOS 27.3 applies events with the three keys (2026-12-24). The
device test checks them again, and on the oldest tvOS at hand. Each of the three keys can be
removed alone. Device test (tvOS 27.3, 2026-12-26): the device applied every edit of the
library, in the search field and in the password dialog; each had the two flags with the
value false and a `sourceRevision` of this form. No device with an older tvOS was at hand.

**`inputSourceState` is not sent.** Kept difference, decided by the maintainer (2026-12-24).
Facts from the code read of iOS 27.3.1 and tvOS 27.3.1:

- The class is `RTIInputSourceState`. Its keys: `im` (a string, the input mode identifier of
  the keyboard of the phone), `mask` (32-bit flags: minimized, hardware keyboard, center
  filled, split, floating, emoji search, candidate bar, candidate selection, phrase
  boundary), and `lsf` and `rsf` (the frames of a split keyboard, only when it is split).
- The Apple TV switches the input mode of its keyboard when `im` differs from its own.
- The real values of `im` and `mask` are runtime values. They were not read.
- The iPhone itself sends no `inputSourceState` on its autofill path
  (`modifyAndFlushTextOperations:`), which is the path that replaces all text (table row 9).
  tvOS then keeps its own keyboard state: `-[UIKBRTIPartner
  _queued_performTextOperations:resultHandler:]` skips the store when the key is not there.

Reason: a made-up `im` could switch the keyboard language of the device, and an operation
without the key is a form that the iPhone also sends.

### D6. One reader for all payloads

`text_input::payload` replaces `text_input::session`. It reads the `_tiStart` answer and the
`_tiStarted` and `_tiC` events, which have the same `_tiD` form:

- No `_tiD` of the data type: `Ok(None)`.
- `_tiV`: the integer, or `None` when it is missing or not an integer. When it is an integer
  other than 1, the archive is not decoded, and the payload has only the version.
- `_tiD` not a binary plist: `Err(InvalidField("_tiD"))`.
- Else the parts that are there: the session UUID (only when it has 16 bytes), the document
  state (`contextBeforeInput`, `contextAfterInput`), the document traits (`prompt`, else
  `title`; the secure flag).

The reader does not decide what a missing part means; the client does (D2). So the reader has
no rule that differs per message.

The secure flag is one bit of the integer `flags` of the archived input traits (key
`tiTraits` of the document traits, class `TITextInputTraits`). The device trace (tasks.md 4.2)
showed the keys but no name for the flag, so the bit comes from a code read of the TextInput
framework (iOS 27.3.1 build 24C101 and tvOS 27.3.1 build 24K330, the same layout in both;
`-[TITextInputTraits encodeWithCoder:]`, `initWithCoder:`, `secureTextEntry` and
`setSecureTextEntry:`):

- The input traits have an integer `version`. When it is not 1, `flags` is the bit field as
  it is in memory, and `secureTextEntry` is bit 24 (mask `0x0100_0000`).
- When `version` is 1 or missing, `flags` has an older layout, and `secureTextEntry` is
  bit 21 (mask `0x0020_0000`).
- The iPhone remote reads the flag with this accessor
  (`-[TVRCKeyboardAttributes(TVRemoteUI) applyToTextField:]`:
  `[[[payload documentTraits] textInputTraits] secureTextEntry]`). It does not take the flag
  from `textContentType`.
- Device (tvOS 27.3, 2026-12-25): every payload had `version` 2. The password field had
  `flags` `0x55024014` (bit 24 set) and the search field `0x54804a86` (bit 24 not set).

`payload` gives `secure` as `Some` of that bit when the document traits have `tiTraits` with an
integer `flags`, and `None` else. The layout of `version` 1 was not seen on a device.

`Event::parse` gives `Event::TextInputChanged` for a `_tiC` event that has a `_tiD` of the data
type, and `None` for one without. So a `_tiC` without data is logged as an ignored event at
`debug`, with its id only (`client.rs:2439`).

Fuzz (AGENTS.md: a parser changes): the targets `companion` and `archive` call `payload` in
place of `session`. `archive` feeds its input as `_tiD` of a `_tiStart` answer and of a `_tiC`
event, with `_tiV` 1, with `_tiV` 2 and without `_tiV`. Both assert the bounds of "Bounds": no
text and no title of a payload has more bytes than 1.5 times the input, and a payload with a
`_tiV` other than 1 has no part. `archive` also builds an `edit_text` archive from its input (text, count
and revision, also 0 and negative revisions) and asserts that it decodes as a binary plist
with the same `insertionText`. The number of fuzz targets stays 13.

### D7. Privacy

- The text events carry no text. `Event` stays `Copy`.
- `Debug` of `TextField` and of `TextPayload` shows lengths (the forms are under "Public
  API"). `Debug` of the client shows only whether a field is kept.
- The kept state and the payloads are text input: they are logged only with `sensitive-logs`.
  The line that exists (`client.rs:2394`) already logs each received message with its content
  under that feature; no new line with content is added. New `debug` lines name only the
  reason: the failed field, or the version.
- The state is dropped at close (D2).

### D8. The text events are registered

The device sends `_tiStarted`, `_tiStopped` and `_tiC` only to a peer that registered them with
`_interest` (device (tvOS 27.3, 2026-12-24)). The iPhone registers them before its `_tiStart`,
and removes them before its `_tiStop` (table row 12). ratv does the same, with the form of
change 1 (one `_interest` event per name):

- The connect queues three `_interest` events, for `_tiStarted`, `_tiStopped` and `_tiC` in
  this order, each with one name in `_regEvents`, right before its `_tiStart`. They are sent
  also when `_tiStart` gets an error or no answer, so that a `_tiStart` of a later text call
  needs no new registration. A text call never registers.
- `close` queues three `_interest` events, for `_tiStarted`, `_tiStopped` and `_tiC` in this
  order, each with one name in `_deregEvents`, right before the place of `_tiStop`, only when
  the connect queued their registration. They are sent also when the text session is not
  started. A connect that fails at a start request still queues the registration with its
  `_tiStart`, also at the deadline of the connect, so its close in the background removes
  seven names (`connection-lifecycle`). Only a `connect` future that is dropped after the
  session started and before the registration was queued (the `TVRCSessionStart` answer is
  held) removes the four names of change 1 and none of the text names (D9).
- The order of the three names in each group is assumed: the order of the iPhone calls was not
  read. The device accepted both forms of the registration that the probe sent.
- Whether `deregisterEventID:` of the iPhone sends an `_interest` on the wire was not read. It is
  assumed, because `registerEventID:` must send one: without it the device sends no text event.
- A failure to queue one of these events follows the rule of change 1 for the `_interest`
  events of the connect and of the close.

### D9. A dropped connect stops the device session

The maintainer decided on 2026-12-25 that the client keeps the session id as soon as
`_sessionStart` is answered without an error, not only after all start requests of the connect
ended. Reason: a caller that drops the `connect` future, for example at its own time limit,
while the device holds an answer, must not leave the device session open. The device answered
`_sessionStart`, so it has a session that only `_sessionStop` ends.

In the code of change 1 the connect keeps the session id only after the `tokio::join!` of all
start requests (`client.rs:727`), and the close sends nothing without a session id
(`client.rs:182`). So a `connect` future that is dropped while the device holds the
`TVRCSessionStart` answer sends no close message, though `_sessionStart` was answered. This
does not match the plain reading of the living requirements `connection-lifecycle` "A dropped
connect future closes the connection" ("as when the client is dropped", and that drop closes a
started session with the close messages) and "A Companion connect that fails at a start
request closes in the background" ("when the session started"). The delta of the first one
says when the session counts as started: the library read a valid `_sessionStart` answer within
the connect step limit. The text of the second one is near the 500-character limit of
`validate --strict`, so the rule is in the first one only. The delta calls such an answer
"valid": it has no error, and the library can read its `_sid`. A `_sessionStart` answer that
the library cannot read counts as an error answer.

Rules (maintainer decisions, 2026-12-25). D9 gives the rules and the invariants; the locks and
fields that hold them are left to tasks.md 5.5, where the code review rounds and the tests check
them.

1. **Only the background task decides whether the session started.** The task reads every
   answer first. It keeps the session id when it reads the answer to the `_sessionStart` of the
   connect without an error and with a `_sid` that it can read, within the connect step limit.
   It keeps the touch id by the same rule, from the answer to the `_touchStart` of the connect
   with a touch id in `_i`. Reason: a drop right after the task read the answer counts as a drop
   after the start, also when the connect future did not run again since (for example in a
   `select!`, or a `timeout` that fires in the same wake).
2. **A close sees all of the kept state or none of it.** A close, also a drop on another thread,
   sees the kept ids and the flag "text registrations queued" all at once or none of them. The
   ids are kept in the shared state that the close reads, and they are stored under the same
   lock that the close holds when it queues the close messages. Reason: a close that sees only a
   part sends only a part of the close messages, for example `_sessionStop` without
   `TVRCSessionStop`.
3. **The result of `connect` follows the task.** The task passes each answer on to the connect
   future, also a late one. The connect treats `_sessionStart` as answered only when the task
   kept the session id. Else the connect fails: with `Error::Timeout` for an answer that the
   task read after the deadline, also an error answer or one without a `_sid`; else with the
   error of an error answer; with `Error::Companion(InvalidField("_sid"))` for an answer
   without a `_sid` that the task can read; or, when no answer came, with the error of the
   request (`Error::Timeout` at the deadline). Reason: the future can read an answer that came
   after the deadline and that the task did not keep. If the future decided from its own result,
   such a connect would return `Ok` with no session id, and its close would send no close
   message. With one place that decides, the result of `connect` and the close messages always
   agree.

The touch id has the same kind of late answer: the future can read a `_touchStart` answer that
came after the deadline and that the task did not keep. The close uses only the id that the
task kept, so it sends no `_touchStop` for such an answer, and `_sessionStop` still ends the
device session. `_touchStart` is optional, so the result of `connect` does not depend on it.

The close sends the messages of the state at the drop. So the client also keeps:

- the flag "text registrations queued", which the connect sets in the same step in which it
  queues the three registrations of D8, so the flag is always exact; the close removes the
  three text names only when it is set;
- the touch id (rule 1);
- the text session value, which the task sets from the `_tiStart` answer (D1).

What a dropped `connect` future sends, by the state at the drop:

| State at the drop | Close messages |
|-------------------|----------------|
| during pair verify | none; the connection closes at once |
| `_sessionStart` not answered, answered with an error, answered in a form that cannot be read, or answered after the deadline | none |
| text registration not queued yet (for example the `TVRCSessionStart` answer is held) | `TVRCSessionStop`, the four `_interest` events with `_deregEvents` of change 1, `_sessionStop`; no `_tiStop`, no `_touchStop`, no text names |
| the text registration was queued (after the `TVRCSessionStart` answer, or at the deadline) | `TVRCSessionStop`, the seven `_interest` events with `_deregEvents`, `_tiStop` when the text session is started, `_touchStop` when the touch id is kept, `_sessionStop` |

A `_tiStart` that still waits at the drop counts as not started, as at the close (D1).

A connect that fails at a start request after the session started closes as the living rule
says: the `tokio::join!` of the start requests ends only after the text registration was
queued, so the last row of the table applies.

Device test: none for D9 (maintainer decision, 2026-12-25). The fake device is enough, because
D9 sends the same close messages in the same order as change 1, which passed on the Apple TV;
only the moment of the decision changes; and a held `TVRCSessionStart` answer cannot be made on
a real Apple TV.

Alternatives:

- Keep the code as it is. Rejected by the maintainer: a dropped connect then leaves the device
  session open, and the living requirements read as if it is stopped.
- The connect future keeps the session id when it reads the `_sessionStart` answer. Rejected by
  the maintainer: the future reads the answer only when it runs again. A drop after the task
  read the answer and before the future ran again sends no close message, and the device
  session stays open.
- The task drops an answer that comes after the deadline, and the connect gets
  `Error::Timeout`. Rejected by the maintainer: the deadline is then checked in two places, by
  the task and by the time limit of the future, and the result of `connect` depends on both.
  D1 drops a late `_tiStart` answer, which is safe there: the task alone sets the text session
  value, and the result of `connect` does not depend on it.
- The task stores the ids one by one, with no lock that the close also holds. Rejected by the
  maintainer: a close on another thread can then see only a part of them (rule 2).

## Public API

`ratv`:

```rust
/// The focused text field. `Debug` shows the lengths of the texts, not the texts:
/// `TextField { text_before_len: 12, text_after_len: 0, title_len: Some(6), secure: Some(true) }`
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextField {
    /// Text before the cursor.
    pub text_before: String,
    /// Text after the cursor.
    pub text_after: String,
    /// Prompt of the field, else its title.
    pub title: Option<String>,
    /// True for a password field. `None` if the device does not say.
    pub secure: Option<bool>,
}

// `companion::Client` and `AppleTv` have the same six calls.
impl AppleTv {
    /// BREAKING (behavior): the whole text, before and after the cursor.
    pub async fn text(&self) -> Result<Option<String>, Error>;
    pub async fn text_field(&self) -> Result<Option<TextField>, Error>;   // new
    pub async fn set_text(&self, text: &str) -> Result<(), Error>;        // same signature
    pub async fn append_text(&self, text: &str) -> Result<(), Error>;     // same signature
    pub async fn clear_text(&self) -> Result<(), Error>;                  // same signature
    /// Deletes `count` characters before the cursor. A character is one grapheme cluster,
    /// what a user sees as one character, as the Apple TV counts it. A count above the number
    /// of characters deletes all text before the cursor.
    pub async fn delete_text(&self, count: u32) -> Result<(), Error>;     // new
}

pub enum Event {
    // ...
    TextInputChanged, // new; `Event` is non-exhaustive
}
```

```rust
let mut events = tv.companion().expect("Companion").events();
if let Some(field) = tv.text_field().await? {
    println!("{} characters", field.text_before.chars().count());
    tv.delete_text(1).await?;          // one character before the cursor
    tv.set_text("new text").await?;    // one `_tiC`
}
while let Ok(event) = events.recv().await {
    if event == Event::TextInputChanged {
        let text = tv.text().await?;   // no request
    }
}
```

`TextField` is in `ratv::companion` and is re-exported at the root of `ratv`. `Event` is the
type of `ratv-companion`, re-exported in `ratv::companion` as today. `TextField` is
non-exhaustive and its values are typed (ADR 0040).

Results of the six calls, in the order in which the cases are checked:

| Case | Result |
|------|--------|
| `AppleTv` without Companion | `Error::NotConnected(Protocol::Companion)` (`apple_tv.rs:742`) |
| the connection is closed | `Error::Closed` |
| the session is not started | the wait of D1; its error ends the call |
| the state is "not readable" | `Error::Companion(InvalidField(name))` |
| no field | reads: `Ok(None)`; writes: `Error::NoTextField` |
| nothing to send | `Ok` |
| the kept text would pass its bound (`append_text`) | an error where `is_too_large` is true |
| the event cannot be queued | `Error::QueueFull`, an error where `is_too_large` is true, or `Error::Closed` |

`ratv-companion` (`ratv_companion::message` and `text_input`):

```rust
pub mod event { pub const TEXT_INPUT_CHANGED: &str = "_tiC"; }
pub enum Event { /* ... */ TextInputChanged }               // new; non-exhaustive

// text_input. BREAKING: `payload` and `TextPayload` replace `session` and `TextSession`.
/// `Debug`: `TextPayload { version: Some(1), uuid: true, text_before_len: Some(12),
/// text_after_len: Some(0), title_len: Some(6), secure: Some(true) }`
#[non_exhaustive]
pub struct TextPayload {
    /// `_tiV`.
    pub version: Option<i64>,
    /// Session UUID.
    pub uuid: Option<[u8; 16]>,
    /// Texts of the document state, if the payload has one.
    pub document: Option<TextDocument>,
    /// Document traits, if the payload has them.
    pub traits: Option<TextTraits>,
}
#[non_exhaustive]
pub struct TextDocument { pub before: String, pub after: String }
#[non_exhaustive]
pub struct TextTraits { pub title: Option<String>, pub secure: Option<bool> }
pub fn payload(msg: &Message<'_>) -> Result<Option<TextPayload>, Error>;

// BREAKING: `edit_text` replaces `insert_text` and `clear_text`.
#[derive(Clone, Copy)]
pub struct TextEdit<'a> {
    /// `deletionCount`, in grapheme clusters, as the Apple TV counts it; the Apple TV
    /// deletes all text before the cursor for a count above its length. 0 leaves it out.
    pub delete: u32,
    /// `insertionText`. Empty leaves it out.
    pub insert: &'a str,
    /// `sourceRevision`, written as given. 0 leaves it out.
    pub revision: i64,
}
pub fn edit_text(uuid: &[u8; 16], edit: &TextEdit<'_>) -> Vec<u8>;
```

`Debug` of `TextDocument`, `TextTraits` and `TextEdit` shows lengths too, because all three
hold text input: `TextDocument { before_len: 12, after_len: 0 }`,
`TextTraits { title_len: Some(6), secure: Some(true) }` and
`TextEdit { delete: 3, insert_len: 2, revision: 1 }`.

`TextInputCommand`, `TextInputStart` and `TextInputStop` do not change.

## Bounds

- The kept text state: one field per connection. A payload of the device replaces parts, it
  never appends. Each text and the title of a payload have at most 1.5 times as many bytes as
  the `_tiD` that held them (UTF-16 text of a binary plist can decode to 1.5 times as many
  bytes of UTF-8), and a `_tiD` is at most one received frame (`DEFAULT_MAX_FRAME_LEN`, 1 MiB,
  `crates/ratv-companion/src/connection.rs:11`). The archive reader has the limits of the
  binary plist decoder (ADR 0005).
- The kept text before and after the cursor together is at most
  `ratv_companion::MAX_MESSAGE_LEN` (about 16 MiB, `connection.rs:17`), in bytes of UTF-8.
  This is the one limit for all sources: the two texts of a payload of the device are
  smaller (at most 3 MiB together), and the
  text of `set_text` must fit into one message, which the outbox checks (`client.rs:420`).
  Only `append_text` can pass it, so only `append_text` has an own check: a call that would
  pass the limit fails with `Error::Companion(FrameTooLarge(len))`, where `len` is the size
  that the kept text would have; nothing is sent.
- The session UUID: exactly 16 bytes, kept as an array.
- `deletionCount`: for `set_text` and `clear_text` at most the kept text in UTF-16 code units,
  which is at most its size in bytes, so it fits into 32 bits; for `delete_text` the `u32` of
  the caller.
- The grapheme walk of `delete_text` reads only the kept text before the cursor and stops after
  `count` clusters; it keeps no buffer.
- `sourceRevision`: two statics of the process, a 32-bit epoch and a 32-bit counter that
  wraps. No buffer.
- Start messages of the connect: 18 (9 requests and 9 events). Close messages that skip the
  outbox limit: 11 (3 of them the text removals).
- `_tiStart`: at most one waits. Its wait is at most `timeout`. A text call sends at most one
  `_tiStart` per wait.
- The calls that wait for a `_tiStart`: each wait ends at the limit of that `_tiStart`. A call
  starts a new wait only in one case: it was polled so late that a newer `_tiStart` has
  finished since (D1). Only then the whole call can take longer than one `timeout`; each of
  its waits still has its own limit, and a call that is polled in time has one wait. There is
  no cap on the number of such restarts, because each needs a late poll by the caller. The
  calls wait on one `Notify`; there is no queue of waiters in the library.
- The `_tiC` events of the library go through the outbox and its limit; a full outbox fails
  the call with `Error::QueueFull`.

## Hot paths

- The read of an event (`dispatch`, `client.rs:2372`): the `Response` branch compares up to
  three more xids (`_tiStart`, `_sessionStart` and `_touchStart`, D1 and D9) under the lock it
  holds already, and reads the clock only for these answers. No allocation is added, so
  `dispatch_allocations` (`client.rs:2786`) still must pass.
- A text event of the device decodes an archive and allocates. It is not a hot path: it comes
  when a person types.
- `text` and `text_field` clone the kept strings. They send nothing. This is less work than
  the two requests of today.
- A write call builds one archive, as today, and one less for `set_text`.

## Risks / Trade-offs

Failure Mode Analysis (parsers, the connection, the public API):

- [The kept state is old, for example when the device sends no `_tiC` after a change by
  another remote] → The device trace reads when the device sends `_tiC` (tasks.md 4.2). The
  device test types on the device and reads `text` (tasks.md 9.1). If the device does not
  report changes, this change is not shipped in this form (ADR 0019) and this file is
  updated. The device sends text events only after their registration, which the plan
  adds (D8).
- [A person types on the device while a text call runs, and a payload of the device without
  the own change replaces the kept state] → Known limit (D2): the kept state stays wrong until
  the next payload of the device. No rule is planned, because `ackSourceRev` does not follow
  own changes.
- [`deletionCount` deletes only before the cursor] → A person cannot move the cursor on tvOS,
  and no payload of the device probe had text after the cursor (2026-12-25). With the cursor
  at the end, the full length emptied the field. D4 names what would change.
- [The grapheme rules of `unicode-segmentation` differ from those of tvOS for some text, for
  example a newer emoji sequence] → `delete_text` then deletes one cluster more or less than
  the kept text shows, and the kept text differs from the device until the next payload. The
  device test deletes "e" with U+0301 and a flag (tasks.md 9.1). `set_text` and `clear_text`
  do not depend on these rules. Device test (tvOS 27.3, 2026-12-26): in the search field the
  device removed an emoji, a flag emoji and "e" with U+0301 as one character each, as the
  library did.
- [A field of the device removes less than one grapheme cluster for one count of
  `deletionCount`] → Seen in the password dialog of the Settings app (`SwiftUI.TVTextField`,
  tvOS 27.3, 2026-12-26) for an emoji and a combined character. The kept text then differs
  from the field, and a later `set_text` or `clear_text` can leave text in the field, until
  the device sends the field again. Plain letters and digits are not affected. Known limit,
  decided by the maintainer: the count is sent as given, as the iPhone remote sends it, and
  the docs name the limit (D4).
- [`delete_text` updates a kept text that is old] → The library sends `count` as given, and the
  device deletes from its own text. Only the kept text can differ, until the next payload of
  the device. The device test deletes after typing on the device.
- [Two text calls at the same time both send `_tiStart`, or one never gets a result] → D1: at
  most one `_tiStart` waits and every call that waits gets its result; tests in tasks.md 5.3.
- [The device refuses a `_tiC` with the new keys, or acts on them in another way] → tvOS 27.3
  applies them (device probe). Device test on the oldest tvOS at hand; each key can be
  removed alone (D5). The device test applied every edit on tvOS 27.3 (2026-12-26). An older
  tvOS was not tested.
- [The device needs `inputSourceState` for some field or keyboard] → The iPhone sends
  operations without it too (D5). The device test runs in a search field and in a password
  field. Both fields applied the edits without it (tvOS 27.3, 2026-12-26).
- [An older tvOS sends no text events, so the state never changes after the connect] → Device
  test on the oldest tvOS at hand. If it fails there, the text calls restart the session on
  such a device as a named difference, and this file is updated before the commit. Not
  tested: no device with an older tvOS was at hand. tvOS 27.3 sent the text events
  (2026-12-26).
- [A password is kept in the text state] → It is in memory only, as the answer of `text` is
  today. It is logged only with `sensitive-logs`, `Debug` shows lengths (ADR 0036), and it is
  dropped at close.
- [A caller relies on `text` as the text before the cursor] → `CHANGELOG.md` marks the change
  **BREAKING** and names `text_field` and its `text_before`.
- [The kept text of a connection uses up to about 16 MiB] → Only when the caller put that
  much text there; a payload of the device is 1 MiB at most.
- [A device sends many or large `_tiC` events] → Each is one frame at most and replaces the
  state; the decoder is bounded; the broadcast channel holds 32 events and a slow receiver
  gets `Lagged`, as today.
- [A text call waits forever] → Each wait ends at the limit of its `_tiStart` or at the close
  (D1). A call has more than one wait only when the caller polled it so late that a newer
  `_tiStart` finished in between ("Bounds").
- [The reader panics or reads too much on bad data] → The fuzz targets `companion` and
  `archive` call it with their bound asserts (D6).
- [The fake device differs from a real device] → It gets the payload forms of the device
  trace (tasks.md 4.4). Tests, fake devices and fuzz targets meet the same rules as library
  code.

Trade-off: the source is a code read of one iOS version. A row marked `assumed` can be wrong.
The device probe and the device test are the check, and a part that fails is not shipped
(ADR 0019).

## Migration Plan

Verification target: unit tests in `ratv-companion` and `ratv`; tests against the fake
Companion device in `crates/ratv/tests`; the fuzz targets `companion` and `archive`; a device
trace and probe before the client code; a test with a real Apple TV as the last step before
the commit. Built with the feature sets of the project context; the code needs `companion`,
and the log test runs with and without `sensitive-logs`.

Device runs (the maintainer starts each run of the guided script; the script sends the
commands itself and logs each with its time; the maintainer acts by hand only to type and to
move the cursor on the device):

| Run | When | What | tvOS |
|-----|------|------|------|
| trace and probe | tasks.md phase 4 | the payloads of the device; `deletionCount` with the full length | 27.3 (AppleTV18,1, 2026-12-25) |
| device test | tasks.md 9.1 | every call in a text field and in a password field; typing on the device; two calls with no wait; focus lost | 27.3 (AppleTV18,1, 2026-12-26; the maintainer has no device with an older tvOS). Result: "Sources and evidence" |
| second run | after the device test | the text of the search field at the connect; whether the device sends `_tiC` for a delete on its keyboard (`text_input_probe` with `recheck`) | 27.3 (AppleTV18,1, 2026-12-26). Result: "Sources and evidence" |

The pull request names the Apple TV model and the tvOS version of each run. No address, device
name or other detail of the test setup goes into a committed file.

Rollback: revert the commit. No stored data changes.

## Open Questions

None. It is not known when the device reports old text for the search field of the TV app
("Sources and evidence"); the library cannot tell, and the limit is documented.

The maintainer answered the points that were asked on 2026-12-24. The list "Choices of
this design, not asked" under "Decisions" has the six choices that the maintainer has not
confirmed; the plan follows them. Two points were checked on a device on 2026-12-25: text
after the cursor (D4: a person cannot move the cursor on tvOS, so the case did not come up),
and the key of the secure flag (D6: a bit of `tiTraits.flags`, found by a code read).
