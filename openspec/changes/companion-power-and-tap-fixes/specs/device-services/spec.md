# Spec Delta

## MODIFIED Requirements

### Requirement: Last known power state
`last_power_state` SHALL return the last power state without a request. Each `SystemStatus` or
`TVSystemStatus` event SHALL set it, also an unknown state. A fetch answer, from the connect, from
`refresh` or from `power_state`, SHALL set it only while there was no event and no known fetch
answer, and an `Unknown` answer SHALL NOT be stored. It SHALL be `Unknown` while the device has not
said. A wake by `play_pause` sets it to `Awake` for a time, see `playback-control`.

#### Scenario: Event before the fetch answer
- **WHEN** the device sends a `SystemStatus` event with `Awake` before it answers the connect fetch with `Asleep`
- **THEN** `last_power_state` returns `Awake`

#### Scenario: Power state from refresh
- **WHEN** the device answered the connect power fetch with an unknown state and answers the power fetch of `refresh` with state 2
- **THEN** `last_power_state` returns `Screensaver`

### Requirement: Turn off records the start of the sleep
`turn_off` SHALL press the `Sleep` key over Companion. When the press works and no sleep start is
known, the client SHALL store the time as the start of the sleep. An `Asleep` event SHALL also
store it when no sleep start is known. An `Awake`, `Screensaver` or `Idle` event SHALL clear it,
and so SHALL a `turn_on` whose press works.

#### Scenario: Sleep from another remote
- **WHEN** no sleep start is known and the device sends an `Asleep` event
- **THEN** the time of the event is the start of the sleep

#### Scenario: Turn off again after a wake
- **WHEN** the caller calls `turn_off`, `turn_on`, and right after its `Wake` press `turn_off` and `turn_on` again
- **THEN** the second `Wake` key is pressed about 6 s after the second `turn_off`

#### Scenario: Turn off while asleep
- **WHEN** the device sent an `Asleep` event 4 s ago and the caller calls `turn_off` and then `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the event

## ADDED Requirements

### Requirement: Turn on fails at once on a closed connection
`turn_on` SHALL fail with `Error::Closed` at once when the Companion connection is closed, without
the wait after a sleep.

#### Scenario: Closed right after sleep
- **WHEN** the caller calls `turn_off`, closes the connection and calls `turn_on`
- **THEN** `turn_on` fails with `Error::Closed` without a wait
