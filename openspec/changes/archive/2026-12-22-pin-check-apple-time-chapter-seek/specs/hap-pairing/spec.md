# Spec Delta

## ADDED Requirements

### Requirement: The PIN rule can be checked before finish
`ratv::is_valid_pin` SHALL return true when the PIN is not empty and has only ASCII digits from 0
to 9, and false for every other text. It SHALL be the rule of "The PIN is checked before it is
used": `PinPrompt::finish` fails with `Error::InvalidArgument(Argument::Pin)` exactly for the PINs
for which it returns false. It SHALL need no prompt and send nothing.

#### Scenario: A PIN of digits
- **WHEN** `is_valid_pin` is called with "1234"
- **THEN** it returns true

#### Scenario: Characters other than ASCII digits
- **WHEN** `is_valid_pin` is called with "12a4", an empty PIN, Arabic-Indic digits, or a PIN with a space or line break
- **THEN** it returns false
