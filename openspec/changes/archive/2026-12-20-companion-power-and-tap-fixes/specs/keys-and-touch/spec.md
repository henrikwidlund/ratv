# Spec Delta

## MODIFIED Requirements

### Requirement: A double tap always releases the key
When a Companion double tap fails or its future is dropped, a guard SHALL queue one up event of the
key, unless the first down event was not sent (see "A double tap sends no release without a
press"). Over MRP, each of the two presses SHALL release its key as `press` does, so an up event
SHALL be queued when the future is dropped after a down event, and no up event SHALL be sent for a
down event that was not sent.

#### Scenario: Double tap canceled
- **WHEN** the future of a Companion `double_tap(Key::Select)` is dropped before the device answers the four events
- **THEN** an up event of `Select` is queued

#### Scenario: Double tap fails
- **WHEN** one of the four events of a Companion `double_tap` fails after the first down event was sent
- **THEN** the call returns the error and an up event of the key is queued

### Requirement: Double tap releases and the outbox limit
The two up events of a Companion `double_tap` SHALL NOT skip the outbox limit, because they are
sent as `button` events; only the up event of its guard skips it. The up events of an MRP
`double_tap` SHALL skip the limit, because it uses `press`.

#### Scenario: Companion double tap fails
- **WHEN** a Companion `double_tap` fails after its first down event was sent
- **THEN** its guard queues one up event, also when the outbox is over 1 MiB

## ADDED Requirements

### Requirement: A double tap sends no release without a press
When the first down event of a Companion `double_tap` fails with an error where
`Error::is_not_sent` is true, the guard SHALL NOT queue an up event.

#### Scenario: Outbox full before the double tap
- **WHEN** the outbox is over 1 MiB and the caller calls a Companion `double_tap`
- **THEN** the call fails with `Error::QueueFull` and the device gets no event of the key
