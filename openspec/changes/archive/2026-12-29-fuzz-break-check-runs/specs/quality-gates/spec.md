# Spec Delta

## MODIFIED Requirements

### Requirement: The reach of a new fuzz check is proved
A change that adds a fuzz target, or a check to a fuzz target, SHALL prove that a 60 s run with no
stored corpus reaches the new check. With a temporary panic at the check, the developer makes 5
such runs. Each run SHALL fail with that panic, and at least 4 of the 5 runs SHALL fail in their
first 10 s. The rest of the 60 s is the margin for a slower computer. The panic SHALL NOT be
committed.

#### Scenario: Check that is reached
- **WHEN** a developer puts a panic at a new check of a fuzz target and runs the target 5 times for 60 s, each time with a new, empty folder for the inputs and with no `-seed=` option
- **THEN** each run fails with that panic, and at least 4 of the 5 runs fail in their first 10 s

#### Scenario: One slow run
- **WHEN** 4 of the 5 runs fail with the panic in their first 10 s and one run fails with it after 15 s
- **THEN** the reach of the check is proved

#### Scenario: Check that is not reached in time
- **WHEN** at least one of the 5 runs does not fail with the panic, or 2 or more of them fail with it later than 10 s
- **THEN** the developer changes the target and makes 5 new runs, and removes the panic only when the proof holds
