# Spec Delta

## MODIFIED Requirements

### Requirement: Turn off records the start of the sleep
`turn_off` SHALL press the `Sleep` key over Companion. When a Companion `press` of `Sleep` works,
also one from `turn_off`, and no sleep start is known, the client SHALL store the time as the
start of the sleep. An `Asleep` event SHALL also store it when no sleep start is known. An
`Awake`, `Screensaver` or `Idle` event SHALL clear it, and so SHALL a Companion `press` of `Wake`
that works and was sent 6 s or more after the start, also one from `turn_on`. Other key calls
SHALL NOT change it.

#### Scenario: Sleep from another remote
- **WHEN** no sleep start is known and the device sends an `Asleep` event
- **THEN** the time of the event is the start of the sleep

#### Scenario: Turn off again after a wake
- **WHEN** the caller calls `turn_off`, `turn_on`, and right after its `Wake` press `turn_off` and `turn_on` again
- **THEN** the second `Wake` key is pressed about 6 s after the second `turn_off`

#### Scenario: Turn off while asleep
- **WHEN** the device sent an `Asleep` event 4 s ago and the caller calls `turn_off` and then `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the event

#### Scenario: Sleep key press
- **WHEN** the caller presses `Key::Sleep` over Companion and right after it calls `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the `Sleep` press

#### Scenario: Wake key press after the wait
- **WHEN** the caller calls `turn_off`, presses `Key::Wake` 7 s later, and then calls `turn_off` and `turn_on`
- **THEN** the second `Wake` is pressed about 6 s after the second `turn_off`

#### Scenario: Wake key press too early
- **WHEN** the caller calls `turn_off`, presses `Key::Wake` right after it, and then calls `turn_on`
- **THEN** the `Wake` of `turn_on` is pressed about 6 s after the `turn_off`
