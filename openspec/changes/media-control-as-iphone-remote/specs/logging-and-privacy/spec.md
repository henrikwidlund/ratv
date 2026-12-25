# Spec Delta

## MODIFIED Requirements

### Requirement: Some ignored Companion data is logged only at trace
A received Companion frame of a type other than encrypted OPACK SHALL be logged at `trace` as
"ignoring frame". A media control event of the form that the connection does not use
(`MediaControlStatus` in the legacy form, `_iMC` in the status form; see `playback-control`),
or one that comes before the form is set, SHALL NOT get the `debug` line for an unknown event,
because the form in use gives the same data.

#### Scenario: A MediaControlStatus event
- **WHEN** the connection uses the legacy media control form and the device sends a `MediaControlStatus` event with debug logs on
- **THEN** no `debug` line says that the event was ignored

#### Scenario: An event before the form is set
- **WHEN** the device sends a `MediaControlStatus` event before it answers the `FetchMediaControlStatus` of the connect, with debug logs on
- **THEN** no `debug` line says that the event was ignored

#### Scenario: An _iMC event in the status form
- **WHEN** the connection uses the status media control form and the device sends an `_iMC` event with debug logs on
- **THEN** no `debug` line says that the event was ignored
