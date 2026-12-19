# Spec Delta

## ADDED Requirements

### Requirement: Every Screensaver key event over Companion is only queued
`key` and `double_tap` of `AppleTv` with `Key::Screensaver` over Companion, and `button` and
`double_tap` of `companion::Client` with `HidCommand::Screensaver`, SHALL only queue the events
and SHALL NOT wait for an answer. `Ok` SHALL mean only that the events were queued. These calls
SHALL NOT fail with `Error::NoAnswer` and SHALL NOT count toward `max_silent_timeouts`.

#### Scenario: Key down and up on an idle device
- **WHEN** `max_silent_timeouts` is 2, the device sends nothing, and the caller sends a down and an up event of `Key::Screensaver` with `key`
- **THEN** both calls return `Ok` without waiting for the request timeout, and the connection stays open

#### Scenario: Double tap of the Screensaver button
- **WHEN** the caller calls `companion::Client::double_tap` with `HidCommand::Screensaver`
- **THEN** the call returns `Ok` once the 4 events are queued, and the device gets down, up, down, up in this order
