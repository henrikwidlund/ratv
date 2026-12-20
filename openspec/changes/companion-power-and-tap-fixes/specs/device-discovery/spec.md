# Spec Delta

## MODIFIED Requirements

### Requirement: DNS message helpers
The DNS parser SHALL read the answer, authority and additional records of a message and skip the
questions. The query builder SHALL write questions of class IN with message id 0. Names SHALL be
written without compression; a trailing dot is optional, and a label longer than 63 bytes SHALL be
cut to at most 63 bytes at a char boundary, so it stays valid UTF-8. The response builder, for
tests and fake devices, SHALL write an authoritative answer with all records in the answer
section.

#### Scenario: A long label
- **WHEN** a name with a label of 70 one-byte chars is written
- **THEN** the label is written with its first 63 bytes

#### Scenario: A long label with multi-byte chars
- **WHEN** a label of 40 two-byte chars (80 bytes) is written
- **THEN** the label is written with its first 31 chars (62 bytes)
