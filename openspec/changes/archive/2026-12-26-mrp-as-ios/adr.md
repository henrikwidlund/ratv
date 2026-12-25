# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: mrp-as-ios

## In-Force ADR Context Reviewed

The ADRs that bind this change:

- docs/adr/0002-protocol-crates-are-sans-io.md - `ratv-mrp` makes no random numbers and reads no process id: the caller gives the UUID texts in `Header` and to `resolve_command`, and the origin name and identifier to `PlayerPathBytes::new`. The random source and the kept path bytes are in `ratv`.
- docs/adr/0003-one-crate-per-protocol-layer.md - the public items of `ratv-mrp` are library API, so the new `Header` argument of the encoders is named as breaking for that crate.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - bunatv and pyatv do not show these details; the iOS code is one more source, and a real Apple TV still decides, so the last task is a device check.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - `Envelope::identifier_uuid` reads at most 36 characters and returns `None` for any other text. A kept client or player message is at most 4096 bytes after encoding; a larger one is cut to its id (and display name, for a client). An encoded player path of more than 12 288 bytes is not kept and not sent. No other limit changes; an answer that field 13 makes larger is still bounded by the 4 MiB message limit.
- docs/adr/0006-parsers-are-fuzzed.md - `identifier_uuid` is a new parser of device data; the `mrp` fuzz target calls it and checks the round trip with `UuidText`, checks the rules of the kept client and player messages and the bound of the path, and compares a message with appended path bytes with one that has the field set.
- docs/adr/0007-one-background-task-per-connection.md - no new task. Answers are still matched by identifier; the identifier is a UUID. The task stores the encoded player path of the active player for the clients as it stores the output UID; the path lock and the outbox lock are never held together.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - no new socket call. The `Disconnected` message is part of the last outbox write, with its write limit.
- docs/adr/0009-connections-close-cleanly-within-one-second.md - the ADR says that MRP sends the rest of the outbox and TEARDOWN. That still holds; one MRP message is written between them. The clean close and its 1 s limit do not change, and a close after an error still sends neither. Not superseded.
- docs/adr/0010-the-caller-owns-reconnects.md - the origin identifier and the kept player path belong to one connection and start again with a new connect.
- docs/adr/0013-mrp-code-is-generated-and-committed.md - no `.proto` file changes and the generated files stay the same: every field that this change sends is in them. design.md says how a field of a later read is added.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - no call changes its protocol.
- docs/adr/0015-errors-are-typed.md - no new error. The volume calls do not wait for the answer that they ask for, so no new failure.
- docs/adr/0018-scope-is-a-remote-control-with-a-display.md - the iOS messages for group sessions, hosted endpoints, discovery mode, microphone connections, listening mode and conversation detection stay out.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - each row group can be dropped alone when the device check fails for it (design.md, "Device check"). The ADR keeps MRP Siri; this change keeps it too, and a value that stops it is dropped.
- docs/adr/0020-playback-follows-the-apps-command-list.md - the routing does not change. The player path of a command names the app whose command list the call used.
- docs/adr/0022-now-playing-is-mrp-with-companion-merged.md - how the MRP value is built does not change; the device check compares it with a run before the change.
- docs/adr/0029-ship-the-bunatv-license-with-ratv-mrp.md - `LICENSE-MIT-bunatv` is not touched, and no `.proto` file changes.
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the new tests wait for the log of the fake device with `WAIT_LIMIT`; the test that no answer makes no later call fail marks its own limit.
- docs/adr/0033-a-pressed-key-is-always-released-no-release-without-a-press.md - a button release still skips the outbox limit; it only gets a unique identifier.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - the player path holds the name of the device and its client and player messages. The sent path is not logged: it is appended as bytes and is not a field of the logged message. `Debug` of `PlayerPathBytes` shows only the length. The request log lines show a UUID in place of a number.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - the voice send and the encoders stay free of allocations, and the merge of a state update that changes no kept field adds no allocation to the decode of the message; their allocation tests measure the new header and the kept messages, with a fixed maximum equal to the strings of the decoded message for the state update, and assert the effect. A new test measures a command with an active app: the player path adds no allocation.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it does not change or correct data from the device. It changes what ratv sends.
- docs/adr/0040-public-values-are-typed.md - `Header` has named fields, `UuidText` is its own type, and the new `ActivePlayer` is non-exhaustive.
- docs/adr/0041-relative-volume-and-fades-wait-for-a-device-test.md - `ADJUST_VOLUME` is not sent.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - nothing of one host is in the library.
- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - in force for Siri over Companion; not touched. Its rules are the model for ADR 0046.
- docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md - covers Companion only; ADR 0046 gives MRP the same rule with `mediaremoted` as the model.

## Repository-Level ADRs Created

- docs/adr/0046-mrp-follows-the-ios-mediaremoted.md - over MRP, ratv sends what `mediaremoted` of iOS sends, as far as the iOS code shows it; values that the read does not show stay; a message that only ratv sends stays while a feature needs it; a real device still decides.

## Notes

- The maintainer decided on 2026-12-24: mimic the device info, the header, the command options, the queue request, the volume messages and the close state; check on a real device as the last step; keep every message that only ratv sends; send a field only when its value is known from the code; `keyboardUpdates` follows iOS and goes back to true when the device check shows that the keyboard messages stop; the breaking `Header` change of `ratv-mrp` is accepted.
- Kept differences that ADR 0046 asks to name: no `senderID`, no `details` in the volume messages, no `label` in a queue request and no visibility field in the client of a player path (each has a part that the read does not show); `systemEndpointUpdates` false and no subscribed player paths in the updates request (on iOS they come from clients of the daemon that were not read); the pairing flags; the unset group and cluster fields; the archive form of a language option; no check of the last supported message type of the device; no error fields in the `Disconnected` message; and the messages of design.md D9.
- Values that the read shows, on a code path that is only assumed: `sendOptions` 0 (assumed: the media controls of the system UI send through `MPCMediaRemoteController`), the random origin identifier (assumed: an Apple TV is not a "companion" device), and a queue request without `cachingPolicy` and without the legacy flag (assumed: the system UI makes a plain queue request; the two `NowPlayingController` classes set `cachingPolicy` 2). `sendOptions` is one part of row group E and can be dropped alone. The set of characters of the origin identifier and the merge of client fields are choices of ratv; the read shows only the shape. They are parts of the player path and are dropped only together with it (group C, and part 33c of group D).
