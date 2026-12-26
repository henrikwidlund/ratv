# Spec Delta

## MODIFIED Requirements

### Requirement: Some calls use Companion only
`power_state`, `turn_on`, `turn_off`, `launch_app`, `open_url`, `apps`, `accounts`,
`switch_account`, `text`, `text_field`, `set_text`, `append_text`, `clear_text`, `delete_text`,
`swipe`, `swipe_direction`, `tap` and `toggle_captions` SHALL use Companion only.
`last_power_state`, `siri_enabled`, `guide_supported` and `media_controls` SHALL read only an
open Companion connection, and give `AttentionState::Unknown` or `None` without one.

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

#### Scenario: Captions toggle without Companion
- **WHEN** a handle with only MRP calls `toggle_captions`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

## ADDED Requirements

### Requirement: toggle_captions reads the Companion caption state
`AppleTv::toggle_captions` SHALL read the caption state from the Companion now playing value,
not from the merged one. A merged value without a caption state SHALL NOT make the call fail,
and a closed Companion connection SHALL NOT move the call to MRP. What it sends is in
`playback-control`.

#### Scenario: Companion has closed
- **WHEN** Companion connected and then closed, MRP is open, and `toggle_captions` is called
- **THEN** the call fails with `Error::Closed` and nothing is sent over MRP

#### Scenario: Both protocols open
- **WHEN** both protocols are open, Companion reported captions off, and `toggle_captions` is called
- **THEN** the request goes over Companion and MRP gets no command

#### Scenario: The merged value has no caption state
- **WHEN** both protocols are open, MRP and Companion report different titles, Companion reported captions off, and `toggle_captions` is called
- **THEN** the device gets `ToggleCaptions` with `CaptionsEnabled` "YES", and the call does not fail with `Error::CaptionsUnknown`
