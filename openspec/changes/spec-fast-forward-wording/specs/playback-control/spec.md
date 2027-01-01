## ADDED Requirements

### Requirement: Only a listed playback rate is sent
For `set_playback_rate(rate)`, a rate that is not finite SHALL fail with
`Error::InvalidArgument(Argument::Rate)`. A rate that the app does not accept SHALL fail with
`Error::NotListed(Command::ChangePlaybackRate)`, also without a command list. Neither SHALL be sent.
Otherwise the call SHALL send the listed rate that `mrp-now-playing` gives for the rate. A caller
should use `play` to get back to normal speed after fast forward or rewind.

#### Scenario: Fast forward rates only
- **WHEN** the app lists `ChangePlaybackRate` with only the rates 8.0 and 24.0, and the caller asks for 1.5
- **THEN** the call fails with `Error::NotListed(Command::ChangePlaybackRate)` and nothing is sent

## REMOVED Requirements

### Requirement: Only listed playback rates are sent
**Reason**: One scenario title used "scan" for fast forward. OpenSpec cannot change a scenario
title in a MODIFIED block, so the requirement gets a new title.
**Migration**: None. The requirement "Only a listed playback rate is sent" of this change has the same rules.
