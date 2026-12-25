# Spec Delta

## MODIFIED Requirements

### Requirement: Keys use Companion, else MRP
`press`, `click`, `double_tap`, `hold`, `key_down`, `key`, `app_switcher` and `context_menu`
SHALL use Companion, else MRP. A key that one protocol lacks SHALL use the other;
the keys of each protocol are in `keys-and-touch`. `control_center` presses `Key::Power`, which
has no MRP button, so it SHALL need Companion. What `click` sends over MRP is in
`keys-and-touch`.

#### Scenario: Key with both protocols open
- **WHEN** both protocols are open and `press(Key::Select)` is called
- **THEN** the press goes over Companion

#### Scenario: A Companion-only key without Companion
- **WHEN** a handle with only MRP calls `press(Key::Guide)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: An MRP-only key without MRP
- **WHEN** a handle with only Companion calls `press(Key::TopMenu)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Mrp)` and nothing is sent

#### Scenario: Control Center without Companion
- **WHEN** a handle with only MRP calls `control_center`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: Control Center after Companion closed
- **WHEN** a handle has both protocols, Companion has closed, MRP is open, and `control_center` is called
- **THEN** the call fails with `Error::Closed` and the MRP device gets no button event

#### Scenario: Click with both protocols open
- **WHEN** both protocols are open and `click(Key::Select)` is called
- **THEN** the click goes over Companion as one `_hidC` message, and no MRP button event is sent

#### Scenario: Click of a Companion-only key without Companion
- **WHEN** a handle with only MRP calls `click(Key::Power)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: Click after both protocols closed
- **WHEN** both protocols of a handle have closed and `click(Key::Select)` is called
- **THEN** the call fails with `Error::Closed`
