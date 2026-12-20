# Spec Delta

## ADDED Requirements

### Requirement: TXT bytes that are not UTF-8 are replaced
The TXT parser SHALL split an entry at its first `=` and SHALL keep the rest, also more `=`, in the
value. In a key or value that is not valid UTF-8, each maximal invalid part, as Unicode defines
it, SHALL be replaced with one U+FFFD, so the entry is kept and nothing fails.

#### Scenario: A value with a bad byte
- **WHEN** a TXT record holds the entry `n\xFFm=\xC3x`
- **THEN** the TXT record has one entry with key `n\u{FFFD}m` and value `\u{FFFD}x`
