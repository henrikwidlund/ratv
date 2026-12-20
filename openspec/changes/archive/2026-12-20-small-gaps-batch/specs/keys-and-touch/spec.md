# Spec Delta

## ADDED Requirements

### Requirement: Touch phases have fixed wire values
A Companion touch event SHALL carry its phase in `_tPh`: 1 for `TouchPhase::Press`, 3 for
`TouchPhase::Hold`, 4 for `TouchPhase::Release` and 5 for `TouchPhase::Click`. `swipe` and `tap`
SHALL send a press as `Press`, a move as `Hold` and a release as `Release`.

#### Scenario: A release
- **WHEN** the caller calls `companion::Client::touch` with `TouchPhase::Release`
- **THEN** the touch event has `_tPh` 4
