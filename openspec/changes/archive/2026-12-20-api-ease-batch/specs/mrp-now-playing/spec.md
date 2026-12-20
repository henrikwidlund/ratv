# Spec Delta

## ADDED Requirements

### Requirement: Position at a system time
`NowPlaying::position_at` SHALL take a `SystemTime` and return the same value as `position` with
that time in MRP time. A time before 2001-01-01 SHALL be a negative MRP time.

#### Scenario: Playing for 5 s
- **WHEN** elapsed is 10 at timestamp 100, the rate is 1.0, the duration is 20 and the time is 105 s after 2001-01-01
- **THEN** `position_at` is 15
