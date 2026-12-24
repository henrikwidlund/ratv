# Spec Delta

## ADDED Requirements

### Requirement: The OPACK encoder writes floats of both sizes
The OPACK encoder SHALL write a 64-bit float with tag `0x36` and 8 bytes, and a 32-bit float
with tag `0x35` and 4 bytes, both little endian. The decoder SHALL read both as the same float
type.

#### Scenario: A 32-bit float
- **WHEN** the value 0.25 is written as a 32-bit float
- **THEN** the output is the byte `0x35` and 4 bytes, and it decodes to the float 0.25
