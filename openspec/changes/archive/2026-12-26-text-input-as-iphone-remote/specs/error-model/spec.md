# Delta: error-model

## MODIFIED Requirements

### Requirement: is_not_sent covers only the failing message
A call that sends more than one message can fail after it sent some of them; then
`Error::is_not_sent` SHALL tell only about the failing message. Examples are `press`, `hold`,
play and pause when they try another command or protocol, and a Companion text call that sent
`_tiStart` (see `device-services`) and then fails with `NoTextField`: it SHALL have sent no
`_tiC` event. `double_tap` and the releases are in `keys-and-touch` and `siri-voice-input`.

#### Scenario: Text call without a text field
- **WHEN** the text session is started, no text field has focus, and `set_text` fails with `Error::NoTextField`
- **THEN** `is_not_sent` is true, and no message was sent for the call

#### Scenario: Text call that started the text session
- **WHEN** the `_tiStart` of the connect got no answer, no text field has focus, and the caller calls `set_text("abc")`
- **THEN** the call sends `_tiStart`, sends no `_tiC`, and fails with `Error::NoTextField`, for which `is_not_sent` is true
