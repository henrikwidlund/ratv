# Spec Delta

## MODIFIED Requirements

### Requirement: Decoders allocate little
The decoders SHALL borrow strings and data from the input. They SHALL allocate only for
containers, for UTF-16 strings in plists, for the TLV8 item list and joined TLV8 fragments, and
for an OPACK object table of more than 16 values. From 32 values in its table, the OPACK decoder
SHALL look up values in a hash set. Tests count these allocations. The reason is in ADR 0037.

#### Scenario: An OPACK string
- **WHEN** an OPACK message that holds only a string is decoded
- **THEN** the decode makes no allocation

#### Scenario: TLV8 without fragments
- **WHEN** a TLV8 message with no value longer than 255 bytes is decoded
- **THEN** the decode allocates only the item list

## ADDED Requirements

### Requirement: The OPACK encoder looks up written values by hash
From 32 values in its table of written values, the OPACK encoder SHALL look up a value by hash, as
the decoder does. Below 32 values, it SHALL search the table in order. Each value in the table
that is written again SHALL become a reference to its first entry in both cases.

#### Scenario: Strings written again past 32 values
- **WHEN** an OPACK array of 40 distinct strings, followed by the strings 0, 15, 16, 31, 32 and 39 again, is encoded
- **THEN** each string written again is a reference to its first entry
