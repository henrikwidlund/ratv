## MODIFIED Requirements

### Requirement: A handle is made from clients that connected on their own
`AppleTv::from_clients` SHALL make a handle from a Companion client, an MRP client, or both,
connected on their own. A caller should pass clients of the same device. It SHALL use those of
the given options that `playback-control` names. `connect_error` SHALL be `None` for
both protocols. A client that has closed SHALL be kept, as in a handle where that protocol
closed.

#### Scenario: Handle from an MRP client
- **WHEN** a caller passes `None` for Companion and a connected MRP client
- **THEN** the handle uses that MRP client for calls that MRP supports
- **AND** `connect_error` returns `None` for both protocols

### Requirement: connect_missing returns a new handle with the missing protocols
`AppleTv::connect_missing` SHALL connect only the protocols that are not open and return a new
handle with them and the open protocols of the old handle. The open protocols SHALL stay
connected, and the old handle SHALL NOT get the new protocols. It SHALL return `None` when all
protocols are open. The new handle SHALL keep the options of the old one that
`playback-control` names.

#### Scenario: MRP closed and connects again
- **WHEN** MRP of a handle has closed, Companion is open, and `connect_missing` is called
- **THEN** a new handle is returned with the open Companion client and a new MRP client
- **AND** the old handle still has the closed MRP client

#### Scenario: All protocols open
- **WHEN** both protocols are open and `connect_missing` is called with valid options
- **THEN** it returns `Ok(None)` and connects nothing
