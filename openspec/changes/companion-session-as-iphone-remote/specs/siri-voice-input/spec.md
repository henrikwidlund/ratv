# Spec Delta

## MODIFIED Requirements

### Requirement: Dropping a Siri releases it
When a `Siri` is dropped without `finish`, or after a `finish` that failed before the release was
sent, the library SHALL queue the release, skipping the outbox size limit. It SHALL NOT queue a
message of the release that was already sent, the Siri key up when the key press was not sent, or
`_siriStop` when the `Siri` read that the start was not sent or a Menu key ended the session (see
`ended`). A Menu key down before that read still sends its `_siriStop`. The next `start_siri`
SHALL then work.

#### Scenario: Dropped while held
- **WHEN** a caller drops a `Siri` after the start
- **THEN** the device gets the release

#### Scenario: Dropped after an endpoint
- **WHEN** the device sent an endpoint after audio was sent and the caller drops the `Siri`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and then `_siriStop`

#### Scenario: Dropped after a Menu key
- **WHEN** a Menu key ended the session and the caller drops the `Siri`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and no `_siriStop`

#### Scenario: Menu before the start error is read
- **WHEN** the device stops reading after the Siri key answers, `_siriStart` is still in the outbox, the caller presses Menu over the same connection, and the caller calls `finish` after the time limit of `_siriStart`
- **THEN** `_siriStart` is removed from the outbox, the `_siriStop` of the Menu key stays queued and is sent without a `_siriStart` when the device reads, and `finish` queues `_hidC` 10 with `_hBtS` 2 and no second `_siriStop`

#### Scenario: The start error is read before Menu
- **WHEN** `_siriStart` was still in the outbox after its time limit, `send` removed it and returned `Error::SendTimeout`, the caller then presses Menu over the same connection and then drops the `Siri`
- **THEN** no `_siriStop` is sent, by the Menu key or by the drop

### Requirement: A Menu key ends the Companion Siri session
When a Menu key down event is sent over a Companion connection while a `Siri` of that connection
has queued `_siriStart` and no `_siriStop`, and has not read that the start was not sent, the
library SHALL send `_siriStop` before the key event, skipping the outbox size limit, and only
once for that session. `Siri::ended` SHALL then be true, audio given after that SHALL NOT be sent
and the call SHALL return `Ok`, and `finish` SHALL send the key release.

#### Scenario: Menu while Siri is held
- **WHEN** a `Siri` over Companion exists and the caller presses Menu over the same connection
- **THEN** the device gets `_siriStop` and then the Menu key, and `ended` is true

#### Scenario: Finish after Menu
- **WHEN** Menu ended the session and the caller calls `finish`
- **THEN** the device gets `_hidC` 10 with `_hBtS` 2 and no `_siriStop`, and `finish` returns `Ok`

#### Scenario: Menu after the Siri read that the start was not sent
- **WHEN** `send` returned `Error::SendTimeout` for `_siriStart`, and the caller then presses Menu over the same connection
- **THEN** the device gets the Menu key and no `_siriStop`, and `ended` stays false
