## ADDED Requirements

### Requirement: The merged rate follows the merged state
The merged rate SHALL be 0 when the merged state is Paused or Stopped and the rate is not 0, because
Companion sends the new state about 0.4 s before the new rate. When the state Playing comes from
Companion with rate 0, the rate SHALL be 1.0. State Playing at a rate that is not a normal playback
speed SHALL be shown as `Seeking`.

#### Scenario: State before rate
- **WHEN** Companion reports Paused while its rate is still 1.0
- **THEN** the merged rate is 0.0

#### Scenario: Fast forward speed from Companion
- **WHEN** Companion reports Playing with rate 4.0 and the app lists no normal speed above 1.0
- **THEN** the merged state is `Seeking`

## REMOVED Requirements

### Requirement: The merged rate matches the merged state
**Reason**: One scenario title used "scan" for fast forward. OpenSpec cannot change a scenario
title in a MODIFIED block, so the requirement gets a new title.
**Migration**: None. The requirement "The merged rate follows the merged state" of this change has the same rules.
