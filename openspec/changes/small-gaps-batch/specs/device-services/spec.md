# Spec Delta

## ADDED Requirements

### Requirement: The text field comes from the _tiStart answer
The library SHALL read the focused text field from the keyed archive in `_tiD` of the `_tiStart`
answer. An answer without `_tiD` SHALL mean that no text field has focus. The text SHALL be
`contextBeforeInput` of the document state, and empty when it is not set or `$null`. A `_tiD`
that is not a binary plist, or that has no session UUID, SHALL fail with
`Error::Companion(InvalidField)`.

#### Scenario: A field with no text
- **WHEN** the `_tiStart` answer has a `_tiD` archive whose `contextBeforeInput` is `$null`
- **THEN** `text` returns `Ok(Some(""))`

#### Scenario: Data that is not a plist
- **WHEN** the `_tiStart` answer has a `_tiD` that is not a binary plist
- **THEN** the text call fails with `Error::Companion(InvalidField("_tiD"))`
