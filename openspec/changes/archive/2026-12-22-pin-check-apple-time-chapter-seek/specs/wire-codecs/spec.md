# Spec Delta

## ADDED Requirements

### Requirement: Apple time converts to and from a system time
`ratv_codec::time::cocoa_time` SHALL convert a `SystemTime` to Apple time: seconds since 2001-01-01
UTC, negative before. `ratv_codec::time::system_time` SHALL convert Apple time to a `SystemTime`,
and return no value when the number is not finite or the time is outside the range of
`SystemTime`. `ratv_mrp` and `ratv::mrp` SHALL give both functions under the same names.

#### Scenario: The start of Apple time
- **WHEN** `system_time` is called with 0
- **THEN** it returns 2001-01-01 00:00:00 UTC, which is 978307200 s after the Unix epoch

#### Scenario: A time before 2001
- **WHEN** `system_time` is called with -5.5
- **THEN** it returns the time 5.5 s before 2001-01-01 00:00:00 UTC

#### Scenario: There and back
- **WHEN** a `SystemTime` of whole seconds is converted with `cocoa_time` and the result with `system_time`
- **THEN** the result is the same `SystemTime`

#### Scenario: Not a number or out of range
- **WHEN** `system_time` is called with NaN, an infinite value, or 1e19
- **THEN** it returns no value
