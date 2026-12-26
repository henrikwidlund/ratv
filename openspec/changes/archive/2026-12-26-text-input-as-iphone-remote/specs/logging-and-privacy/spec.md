# Delta: logging-and-privacy

## MODIFIED Requirements

### Requirement: Debug of account data and text input shows lengths only
`Debug` of `ratv_companion::Account` SHALL show the lengths of its id and name. `Debug` of
`ratv_companion::text_input::TextPayload` and of `TextField` SHALL show the lengths of the
texts and of the title and whether a session UUID is there, not their content, also with the
feature `sensitive-logs`. The secure flag and the payload version SHALL be shown as they are.

#### Scenario: Debug of an account
- **WHEN** a caller formats an `Account` with id `id-123` and name `Jane Doe` with `{:?}`
- **THEN** the output is `Account { id_len: 6, name_len: 8 }`

#### Scenario: Debug of a text session
- **WHEN** a caller formats a `TextPayload` with the version 1, a session UUID, the text `typed secret` before the cursor, no text after it, the title `Search` and the secure flag true with `{:?}`
- **THEN** the output is `TextPayload { version: Some(1), uuid: true, text_before_len: Some(12), text_after_len: Some(0), title_len: Some(6), secure: Some(true) }`

#### Scenario: Debug of a text payload with only a session UUID
- **WHEN** a caller formats a `TextPayload` with no version, a session UUID and no other part with `{:?}`
- **THEN** the output is `TextPayload { version: None, uuid: true, text_before_len: None, text_after_len: None, title_len: None, secure: None }`

#### Scenario: Debug of a text field
- **WHEN** a caller formats a `TextField` with the text `typed secret` before the cursor, no text after it, the title `Search` and the secure flag true with `{:?}`
- **THEN** the output is `TextField { text_before_len: 12, text_after_len: 0, title_len: Some(6), secure: Some(true) }`

## ADDED Requirements

### Requirement: Text input events carry no text
`Event::TextInputStarted`, `Event::TextInputStopped` and `Event::TextInputChanged` SHALL carry no
text and no other data of the text field. A caller reads the field with `text` or `text_field`.

#### Scenario: Debug of a text changed event
- **WHEN** the device sends a `_tiC` event for a field that holds `typed secret` and a receiver formats the event with `{:?}`
- **THEN** the output is `TextInputChanged`

### Requirement: The text state of the device is logged only with sensitive-logs
The text, the title and the session UUID of a text payload of the device, and the kept text
state, are text input: without the feature `sensitive-logs`, no log line SHALL hold them, at any
level. A payload that the library cannot read or does not use SHALL be logged at `debug` with the
reason only, for example the name of the field or the version. Of the text state, `Debug` of
`companion::Client` and of `AppleTv` SHALL show only whether a text field is kept, also with
`sensitive-logs`.

#### Scenario: The user types on the device
- **WHEN** the device sends a `_tiC` event for a field with the title `Search` that holds `typed secret`, with trace logs on and without `sensitive-logs`
- **THEN** no log line holds `typed secret` or `Search`

#### Scenario: A payload that is not a plist
- **WHEN** the device sends a `_tiStarted` event whose `_tiD` holds the bytes of `typed secret` and is not a binary plist, with trace logs on and without `sensitive-logs`
- **THEN** a `debug` line names `_tiD`, and no log line holds `typed secret`

#### Scenario: Debug of a client with a kept text field
- **WHEN** a caller formats a `companion::Client` and an `AppleTv` with `{:?}` while a field with the title `Search` that holds `typed secret` is kept
- **THEN** no output holds `typed secret`, `Search` or the bytes of the session UUID

### Requirement: Debug of the text parts and of a text edit shows lengths only
`Debug` of `ratv_companion::text_input::TextDocument`, `TextTraits` and `TextEdit` SHALL show the
lengths of their texts, not the texts, also with the feature `sensitive-logs`. Counts, the
revision and the secure flag SHALL be shown as they are.

#### Scenario: Debug of a text document
- **WHEN** a caller formats a `TextDocument` with the text `typed secret` before the cursor and no text after it with `{:?}`
- **THEN** the output is `TextDocument { before_len: 12, after_len: 0 }`

#### Scenario: Debug of text traits
- **WHEN** a caller formats a `TextTraits` with the title `Search` and the secure flag true with `{:?}`
- **THEN** the output is `TextTraits { title_len: Some(6), secure: Some(true) }`

#### Scenario: Debug of a text edit
- **WHEN** a caller formats a `TextEdit` with the delete count 3, the text `de` and the revision 1 with `{:?}`
- **THEN** the output is `TextEdit { delete: 3, insert_len: 2, revision: 1 }`
