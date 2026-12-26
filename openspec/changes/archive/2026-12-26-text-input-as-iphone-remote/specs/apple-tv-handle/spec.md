# Delta: apple-tv-handle

## MODIFIED Requirements

### Requirement: Some calls use Companion only
`power_state`, `turn_on`, `turn_off`, `launch_app`, `open_url`, `apps`, `accounts`,
`switch_account`, `text`, `text_field`, `set_text`, `append_text`, `clear_text`, `delete_text`,
`swipe`, `swipe_direction` and `tap` SHALL use Companion only. `last_power_state`,
`siri_enabled`, `guide_supported` and `media_controls` SHALL read only an open Companion
connection, and give `AttentionState::Unknown` or `None` without one.

#### Scenario: Siri setting after Companion closed
- **WHEN** Companion has closed and `siri_enabled` is called
- **THEN** it returns `None`

#### Scenario: Swipe by direction without Companion
- **WHEN** a handle with only MRP calls `swipe_direction`, with any distance, also 0.0
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: Tap without Companion
- **WHEN** a handle with only MRP calls `tap`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and no Select key goes over MRP

#### Scenario: A text call without Companion
- **WHEN** a handle with only MRP calls `text_field` or `delete_text(1)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent
