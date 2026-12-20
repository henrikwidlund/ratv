# Spec Delta

## MODIFIED Requirements

### Requirement: Allocation tests check the effect of each call
In every allocation test, each measured call SHALL also check its effect: a value that differs from
the value before the call, or, for a call that must change nothing, that nothing changed. So a
change that skips a code path fails the test.

#### Scenario: Skipped update
- **WHEN** a change makes a measured now playing update return before it stores the new value
- **THEN** the allocation test fails, though the number of allocations went down

#### Scenario: Skipped decode
- **WHEN** a change makes a measured OPACK decode return a value without its entries
- **THEN** the allocation test fails, though the number of allocations went down
