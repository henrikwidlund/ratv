# Spec Delta

## ADDED Requirements

### Requirement: is_not_sent after a launch that fell back
When `launch_app` sent `LaunchApp`, got the missing handler error and then fails at
`_launchApp`, `Error::is_not_sent` SHALL tell only about `_launchApp`: true means that
`_launchApp` was not sent, and `LaunchApp` was sent in each case.

#### Scenario: The legacy launch request is not sent
- **WHEN** the device answered `LaunchApp` with `_ec` 58822 and `_launchApp` is refused because the outbox is full
- **THEN** `launch_app` fails with `Error::QueueFull`, `is_not_sent` is true, and the device got `LaunchApp` and no `_launchApp`
