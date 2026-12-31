# Spec Delta

## MODIFIED Requirements

### Requirement: Queries are sent again each second
The scan SHALL send a round of queries to each target at the start and then every 1 s until it
ends. A round of this interval SHALL always send the first query, and then the queries for the
records that are still missing, when there are any.

#### Scenario: A lost answer and no missing records
- **WHEN** the first answer of a device is lost and no record of another device is missing
- **THEN** the scan sends the first query again 1 s later

#### Scenario: A lost answer while records are missing
- **WHEN** the first answer of one device is lost and another device still misses records
- **THEN** the next round of the 1 s interval sends the first query and the queries for the missing
  records

### Requirement: A scan of direct targets ends when every target answered
When no target is a multicast address, the scan SHALL end as soon as every target has answered
and all records are complete, or at the timeout. After an answer that leaves records missing, it
SHALL ask for these records within 100 ms: in an early round, or in the round of the 1 s interval
when that one is due first. An early round SHALL NOT send the first query. With a multicast target,
`scan` SHALL run until the timeout.

#### Scenario: One direct target
- **WHEN** the only target is a TV address with port 5353, and the TV first sends only the PTR record
- **THEN** the scan asks for the rest within 100 ms and returns the device as soon as its records are complete

#### Scenario: An answer that names no service
- **WHEN** the only target is a direct target, and its answer names no service of the scan
- **THEN** the scan sends the first query again 1 s after the one before, and nothing earlier

#### Scenario: A target that cannot be sent to
- **WHEN** one of the direct targets is `fe80::1` without a scope id
- **THEN** the scan runs until the timeout

### Requirement: Device helpers
A device SHALL give its name from the first of the Companion, AirPlay and MRP services, else from
RAOP after the `@`, else the host. `identifier` SHALL be AirPlay `deviceid`, else MRP
`UniqueIdentifier`, else Companion `rpMRtID`; `identifiers` SHALL give all of them in that order
without repeats (exact byte match). `output_uid` SHALL be AirPlay `psi`, else AirPlay `pi`. TXT
keys SHALL compare with ASCII case ignored.

#### Scenario: Same id in two services
- **WHEN** AirPlay `deviceid` and Companion `rpMRtID` have the same value
- **THEN** `identifiers` gives the value one time

#### Scenario: A speaker without `psi`
- **WHEN** the AirPlay TXT record of a speaker has `pi` and no `psi`
- **THEN** `output_uid` gives the value of `pi`
