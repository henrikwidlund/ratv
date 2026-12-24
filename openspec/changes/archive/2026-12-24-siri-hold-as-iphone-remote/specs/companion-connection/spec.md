# Spec Delta

## MODIFIED Requirements

### Requirement: Connect runs pair verify and then the start requests
`companion::Client::connect` SHALL open a TCP connection, run HAP pair verify with the credentials,
turn on encryption, and then send these start messages at once, without waiting between them:
`_systemInfo`, `_touchStart`, `_sessionStart`, `TVRCSessionStart`, `_tiStart`, the `_interest`
event registration, `FetchAttentionState`, `FetchSupportedActionsEvent`,
`FetchCurrentNowPlayingInfoEvent` and `FetchSiriStatus`. It SHALL return after each of them was
answered or reached its time limit.

#### Scenario: A device that answers all start requests
- **WHEN** `connect` is called for a device that answers every start request
- **THEN** it returns a connected client after the last answer

#### Scenario: A device that does not know FetchSiriStatus
- **WHEN** the device answers `FetchSiriStatus` with an error
- **THEN** `connect` returns a connected client

### Requirement: Answers match their request by transaction id
Each Companion message SHALL be an OPACK dictionary with `_x` (transaction id), `_t` (1 event,
2 request, 3 response) and `_c` (content). An event and a request SHALL also have `_i`
(identifier); a response that the library sends SHALL have none. Each request SHALL get the next
value of a counter that starts at a random value below 65,536. A response SHALL answer the
waiting request with the same `_x`. A response that no request waits for SHALL be dropped.

#### Scenario: Two requests answered in reverse order
- **WHEN** two requests wait and the device answers the second one first
- **THEN** each call returns the answer with its own `_x`

#### Scenario: An answer nobody waits for
- **WHEN** the device sends a response whose `_x` matches no waiting request
- **THEN** the response is dropped and the connection stays open

#### Scenario: A response from the library
- **WHEN** the library answers a request of the device
- **THEN** the response has the `_x` of the request and no `_i`
