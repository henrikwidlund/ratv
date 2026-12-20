# Spec Delta

## MODIFIED Requirements

### Requirement: Media control flag values
`MediaControlFlags` SHALL have the constants `PLAY` 0x0001, `PAUSE` 0x0002, `NEXT_TRACK` 0x0004,
`PREVIOUS_TRACK` 0x0008, `FAST_FORWARD` 0x0010, `REWIND` 0x0020, `VOLUME` 0x0100,
`SKIP_FORWARD` 0x0200 and `SKIP_BACKWARD` 0x0400, each of type `MediaControlFlags`. `contains`
SHALL take a `MediaControlFlags` and be true when all its bits are set, and `is_empty` when no bit
is set.

#### Scenario: Two bits
- **WHEN** the flags are 0x0003
- **THEN** `contains(MediaControlFlags::PLAY | MediaControlFlags::PAUSE)` is true and `is_empty()` is false

## ADDED Requirements

### Requirement: Media control flags join with |
`|` on two `MediaControlFlags` SHALL give the flags with the bits of both.

#### Scenario: Play and volume
- **WHEN** a caller joins `MediaControlFlags::PLAY | MediaControlFlags::VOLUME`
- **THEN** the result is `MediaControlFlags(0x0101)`
