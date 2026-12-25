# Spec Delta

## ADDED Requirements

### Requirement: A Menu click ends the Companion Siri session
A click of the Menu key over Companion (`click`, one `_hidC` message with `_hBtS` 0) SHALL count
as a Menu key down event for the rule "A Menu key ends the Companion Siri session": `_siriStop`
is sent before the click under the same conditions. The session SHALL be ended also when the
click then fails.

#### Scenario: Menu click while Siri is held
- **WHEN** a `Siri` over Companion exists and the caller calls `click` with the Menu key over the same connection
- **THEN** the device gets `_siriStop` and then `_hidC` with the Menu code and `_hBtS` 0, and `ended` is true

#### Scenario: Menu click with a full outbox
- **WHEN** a `Siri` over Companion exists, the outbox is over 1 MiB, and the caller calls `click` with the Menu key over the same connection
- **THEN** the click fails with `Error::QueueFull`, the device gets `_siriStop`, and `ended` is true

#### Scenario: Menu click without a Siri session
- **WHEN** no `Siri` of the connection exists and the caller calls `click` with the Menu key
- **THEN** the device gets the `_hidC` message and no `_siriStop`
