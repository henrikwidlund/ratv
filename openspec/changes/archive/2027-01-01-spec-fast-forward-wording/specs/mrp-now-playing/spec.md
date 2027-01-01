## RENAMED Requirements

- FROM: `### Requirement: Normal speed or scan speed`
- TO: `### Requirement: Normal speed, or fast forward or rewind speed`

## ADDED Requirements

### Requirement: The state depends on the rate
`state` SHALL be the playback state of the player, with these changes: `None` for a paused
player whose item has no metadata; `Paused` for state Playing with a now playing info rate of 0;
`Seeking` for state Playing at a rate that is not a normal playback speed (see
`is_playback_speed`).

#### Scenario: Playing at a fast forward speed
- **WHEN** the player is Playing with rate 8.0 and the app lists no normal speed above 1.0
- **THEN** `state` is `Seeking`

#### Scenario: Playing with info rate 0
- **WHEN** the player is Playing and the now playing info has rate 0
- **THEN** `state` is `Paused`

#### Scenario: Paused player without an item
- **WHEN** the player state is Paused and the player has no item metadata
- **THEN** `state` is `None`

### Requirement: The normal playback speeds
`playback_speeds` SHALL return the listed rates above 0 and up to 2.0, with 1.0 added, sorted,
with rates within 0.01 counted as one. It SHALL be empty when the app lists no such rate other
than 1.0. A caller should show them only when the playback rate command is enabled.

#### Scenario: Fast forward rates only
- **WHEN** the app lists the rates 4.0 and 8.0
- **THEN** `playback_speeds()` is empty

#### Scenario: Normal speeds
- **WHEN** the app lists the rates 0.5, 1.0, 1.5 and 8.0
- **THEN** `playback_speeds()` is 0.5, 1.0 and 1.5

## REMOVED Requirements

### Requirement: The state reflects the rate
**Reason**: One scenario title used "scan" for fast forward. OpenSpec cannot change a scenario
title in a MODIFIED block, so the requirement gets a new title.
**Migration**: None. The requirement "The state depends on the rate" of this change has the same rules.

### Requirement: Normal playback speeds
**Reason**: One scenario title used "scan" for fast forward. OpenSpec cannot change a scenario
title in a MODIFIED block, so the requirement gets a new title.
**Migration**: None. The requirement "The normal playback speeds" of this change has the same rules.
