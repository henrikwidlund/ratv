# Spec Delta

## ADDED Requirements

### Requirement: Position at a system time
`position_at` SHALL follow the rule of the MRP `NowPlaying::position_at` in `mrp-now-playing`: the
value of `position` with the `SystemTime` in MRP time.

#### Scenario: Playing for 5 s
- **WHEN** elapsed is 10 at timestamp 100, the rate is 1.0, the duration is 20 and the time is 105 s after 2001-01-01
- **THEN** `position_at` is 15
