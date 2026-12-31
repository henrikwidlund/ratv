# device-discovery Specification

## Purpose

Finds Apple TV devices on the local network with mDNS and gives their addresses, ports and
identifiers, so that a caller can pair and connect without typing an address. It also works when
multicast is blocked and over IPv6. Across subnets or VLANs, discovery and pairing work when an
mDNS reflector forwards the multicast traffic.

## Requirements

### Requirement: Scan defaults
`ScanOptions::default()` SHALL scan for 3 s, send to the IPv4 mDNS group `224.0.0.251:5353`, bind
to `0.0.0.0:0`, and ask for the Companion, AirPlay, MRP and RAOP service types. The first query
SHALL hold one PTR question for each service type.

#### Scenario: Default scan
- **WHEN** `scan` runs with `ScanOptions::default()`
- **THEN** it sends PTR questions for `_companion-link._tcp.local`, `_airplay._tcp.local`, `_mediaremotetv._tcp.local` and `_raop._tcp.local` to `224.0.0.251:5353` and returns after 3 s

### Requirement: Queries are sent from a free port
The scan SHALL send its queries from the bound address, which by default has port 0, so that the
system picks a free port. Devices then answer by unicast to that port, and port 5353 on the client
does not need to be free. A caller should keep port 0: a scan bound to port 5353 gets no answers,
because devices then answer by multicast, which this socket does not receive.

#### Scenario: Another mDNS responder on the client
- **WHEN** another program on the client uses port 5353
- **THEN** the scan still binds and gets the answers of the devices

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

### Requirement: Follow-up queries fit in one packet
Queries for missing SRV, TXT and address records SHALL be split so that each query is at
most 1200 bytes, except a query with one question that is longer by itself. Each round SHALL send
all of them. An instance name with a dot SHALL be asked for as one label.

#### Scenario: Many missing records
- **WHEN** 40 instances miss their records
- **THEN** each follow-up query is at most 1200 bytes and one round asks for all missing records

#### Scenario: A name with a dot
- **WHEN** the instance `Mr. TV._airplay._tcp.local` misses its SRV record
- **THEN** the query asks for `mr. tv` (in lower case) as one label under `_airplay._tcp.local`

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

### Requirement: The scan runs in the task of the caller
`scan` and `scan_until` SHALL NOT start a task. They SHALL run in the task of the caller, and no
work of the scan is left when they return.

#### Scenario: A scan returns
- **WHEN** `scan` returns
- **THEN** no task of the scan is left running

### Requirement: scan_until ends on the caller's condition
`scan_until` SHALL call the given function after each valid answer with each device that has a
service with all records, and SHALL end as soon as the function returns true. It SHALL return all
devices found until then. The function sees the same device many times, and only with the
services that have all records, so a caller should check for the services it needs. With a very
long timeout and no network, `scan_until` does not return, because the send error comes only at
the timeout.

#### Scenario: The wanted device answers
- **WHEN** the function returns true for the device with a given identifier
- **THEN** the scan ends at once and returns the devices found so far

### Requirement: A scan returns devices with incomplete records
`scan` and `scan_until` SHALL return every device that has at least one service with an SRV record.
The TXT record of a service can be missing; the service then has no TXT values. The A and AAAA
records can be missing; the device then has the address that the answer came from (see the source
address rule below). Only the function of `scan_until` SHALL get devices whose services have all
records. `Device::socket_addr` SHALL give no address for a service type that the device does not
have.

#### Scenario: A device that sent no TXT record
- **WHEN** a device answers with PTR, SRV and A records but no TXT record before the scan ends
- **THEN** `scan` returns the device, and its service has no TXT values

#### Scenario: A device without a Companion service
- **WHEN** a returned device has only an AirPlay service
- **THEN** `socket_addr` for Companion gives no address

### Requirement: Scan errors
The scan SHALL fail with `Error::Io` when the socket cannot be bound, and when every send failed;
the second error SHALL be the last send error and come at the timeout. With no targets it SHALL
return an empty list at once without binding. With a zero timeout, or when queries were sent and
no device answered, it SHALL return an empty list.

#### Scenario: Network down
- **WHEN** every send fails during the scan
- **THEN** the scan returns `Error::Io` with the last send error when the timeout ends

#### Scenario: Nobody answers
- **WHEN** at least one query was sent and no device answered
- **THEN** the scan returns an empty list

### Requirement: Invalid answers are ignored
The scan SHALL ignore an answer that is not a valid DNS message and keep scanning. The DNS parser
SHALL refuse names longer than 255 bytes and names with more than 64 compression pointers, and
SHALL never panic on any input.

#### Scenario: A broken packet
- **WHEN** a packet with the bytes "bad" arrives during the scan
- **THEN** the scan ignores it and still returns the devices from valid answers

### Requirement: The scan works over IPv6
The scan SHALL bind to an IPv6 address when `ScanOptions::bind` is one. A socket bound to `[::]`
SHALL also send to IPv4 targets, as IPv4-mapped addresses, where the system allows it. A
link-local IPv6 address in an answer SHALL get the scope id of the IPv6 address that the answer
came from. A socket bound to a specific IPv6 address sends only to IPv6 targets.

#### Scenario: IPv6 multicast with a scope id
- **WHEN** the scan binds to `[::]:0` and sends to `ff02::fb` port 5353 with the scope id of an interface
- **THEN** link-local addresses of the devices that answer have that scope id

### Requirement: Link-local addresses need an answer over IPv6
A link-local IPv6 address SHALL get a scope id only from an answer that came over IPv6 with a
scope id. An answer over IPv4, or from a global IPv6 address, usually gives no scope id. A caller
that needs link-local addresses should bind to an IPv6 address and send to `ff02::fb` or to a
link-local address of the device, each with the scope id of the interface.

#### Scenario: Answer over IPv4
- **WHEN** a device answers over IPv4 with an AAAA record `fe80::1`
- **THEN** the device has `fe80::1` with scope id 0

### Requirement: Removed records are not used
Records with a TTL of 0 SHALL NOT be used, because a device sends them when it removes a record.

#### Scenario: A goodbye record
- **WHEN** an answer has an SRV record with TTL 0
- **THEN** the service gets no port from it

### Requirement: Only Apple TV service types are kept
The collector SHALL keep only services of the Companion, AirPlay, MRP and RAOP types. SRV and TXT
records of other service types, such as `_device-info._tcp`, SHALL be ignored. Instance names
SHALL compare with ASCII case ignored, and host names SHALL be kept in lower case.

#### Scenario: Device info record
- **WHEN** an answer has a TXT record for `TV._device-info._tcp.local`
- **THEN** no service is added for it and the scan can still complete

### Requirement: Device addresses follow fixed rules
Device addresses SHALL be in this order: IPv4, IPv6 that is not link-local, link-local IPv6 with a
scope id, link-local IPv6 without one. An IPv4-mapped IPv6 address SHALL be stored as IPv4.
Unspecified, multicast and IPv4 broadcast addresses SHALL be left out. Only link-local IPv6
addresses SHALL have a scope id that is not 0.

#### Scenario: An IPv4-mapped AAAA record
- **WHEN** a device sends the AAAA record `::ffff:192.0.2.5`
- **THEN** the device has the IPv4 address `192.0.2.5`

#### Scenario: A multicast address
- **WHEN** a device sends an A record with a multicast address
- **THEN** the address is not in the device's list

### Requirement: Repeated addresses are merged
When an address of a host comes again, the collector SHALL merge it. An address with scope
id 0 SHALL NOT be added when the host already has the same IP. An address with a known scope id
SHALL replace the scope id 0 of the same IP. A link-local IPv6 address from AAAA records of two
links SHALL be listed once for each link.

#### Scenario: The same AAAA record without and with a scope id
- **WHEN** a host gets the AAAA record `fe80::1` first in an answer with no scope id and then in an answer from a source with scope id 3
- **THEN** the device has one entry for `fe80::1`, with scope id 3

#### Scenario: The same link-local address on two links
- **WHEN** a host gets the AAAA record `fe80::1` in answers from sources with scope id 3 and scope id 4
- **THEN** the device has two entries for `fe80::1`, one with scope id 3 and one with scope id 4

### Requirement: The source address helps when no record address can be used
When a device has no address that can be used to connect (no kept A or AAAA record, or only
link-local IPv6 without a scope id), the device SHALL get the source address of its first service.
Services are in order of the instance name, with ASCII case ignored.

#### Scenario: Answer without address records
- **WHEN** a device answers with PTR, SRV and TXT records but no A or AAAA record
- **THEN** the device address is the address the answer came from

### Requirement: Source addresses of answers
For each service the collector SHALL keep the first source address it gets. An unspecified,
multicast or IPv4 broadcast source SHALL NOT be used as an address, but its IPv6 scope id SHALL
still be used. The port of the source SHALL NOT be used.

#### Scenario: A multicast source
- **WHEN** an answer comes from a multicast source address
- **THEN** that address is not used as a device address

### Requirement: The collector is bounded
The collector SHALL keep at most 1024 service instances, 1024 hosts with an address and 16 addresses
for each host. Records for a new instance, host or address past a limit SHALL be ignored.

#### Scenario: Many instances
- **WHEN** answers name 2000 different instances
- **THEN** the collector keeps 1024 of them and ignores the others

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

### Requirement: Device version, features and address text
`os_version` SHALL be AirPlay `osvers`. `airplay_features` SHALL read AirPlay `features` as
`0xLOW` or `0xLOW,0xHIGH` into one 64-bit value, and give no value when a part is not hex. An
address SHALL show as its IP, with `%` and the scope id when the scope id is not 0, and its socket
address SHALL keep the scope id.

#### Scenario: AirPlay features in two parts
- **WHEN** AirPlay `features` is `0x4A7FDFD5,0xBC157FDE`
- **THEN** `airplay_features` gives `0xBC157FDE4A7FDFD5`

### Requirement: The Apple TV check uses the model
`is_apple_tv` SHALL be true only when the model starts with `AppleTV`, a major number of 5 or
higher that fits in 32 bits, and a comma. The part after the comma SHALL NOT be checked. The model
SHALL come from AirPlay `model`, else Companion `rpMd`, else MRP `ModelName`. MRP `ModelName` is a
product name such as `Apple TV`, so a model from it does not match.

#### Scenario: A HomePod
- **WHEN** the model is `AudioAccessory5,1`
- **THEN** `is_apple_tv` is false

#### Scenario: An Apple TV 4K
- **WHEN** the model is `AppleTV14,1`
- **THEN** `is_apple_tv` is true

### Requirement: A device gives the endpoints to pair and connect
`Device::socket_addr` SHALL give the first device address, with its scope id, and the port of the
service. `Endpoints::from(&Device)` SHALL take the Companion and AirPlay addresses of the device
this way.

#### Scenario: Endpoints from a scan result
- **WHEN** a device has a Companion service on port 49153 and the first address `192.0.2.5`
- **THEN** `Endpoints::from` gives the Companion address `192.0.2.5:49153`

#### Scenario: Only a link-local address without a scope id
- **WHEN** the only address of a device is the link-local IPv6 address `fe80::1` with scope id 0
- **THEN** `socket_addr` gives `fe80::1` with scope id 0, which cannot be used to connect

### Requirement: The collector reports what is missing
The collector SHALL be complete when it has at least one service and no SRV, TXT or address
record is missing. A host address SHALL count as known when the service has a source address.
The follow-up queries SHALL ask for the missing records and SHALL give nothing when none are
missing. When the host limit is reached, a service whose host was not kept SHALL stay incomplete
unless it has a usable source address.

#### Scenario: Nothing is missing
- **WHEN** every service has its SRV, TXT and address records
- **THEN** the collector is complete and gives no follow-up query

### Requirement: The collector gives all or only complete devices
`devices` SHALL give every device with a service that has an SRV record. `complete_devices` SHALL
give only the services with SRV, TXT and an address.

#### Scenario: A service without TXT
- **WHEN** a service has SRV and address records but no TXT record
- **THEN** `devices` includes it and `complete_devices` leaves it out

### Requirement: DNS message helpers
The DNS parser SHALL read the answer, authority and additional records of a message and skip the
questions. The query builder SHALL write questions of class IN with message id 0. Names SHALL be
written without compression; a trailing dot is optional, and a label longer than 63 bytes SHALL be
cut to at most 63 bytes at a char boundary, so it stays valid UTF-8. The response builder, for
tests and fake devices, SHALL write an authoritative answer with all records in the answer
section.

#### Scenario: A long label
- **WHEN** a name with a label of 70 one-byte chars is written
- **THEN** the label is written with its first 63 bytes

#### Scenario: A long label with multi-byte chars
- **WHEN** a label of 40 two-byte chars (80 bytes) is written
- **THEN** the label is written with its first 31 chars (62 bytes)

### Requirement: TXT records are read with few checks
The TXT parser SHALL read length-prefixed `key=value` entries, SHALL give an entry without `=` an
empty value, SHALL skip empty entries, and SHALL ignore a tail that is cut off.

#### Scenario: A TXT entry without a value
- **WHEN** a TXT record holds the entry `flag`
- **THEN** looking up `flag` gives an empty value

#### Scenario: A cut-off TXT entry
- **WHEN** the TXT data has a length byte of 9 followed by only 5 bytes
- **THEN** the TXT record has no entries

### Requirement: TXT bytes that are not UTF-8 are replaced
The TXT parser SHALL split an entry at its first `=` and SHALL keep the rest, also more `=`, in the
value. In a key or value that is not valid UTF-8, each maximal invalid part, as Unicode defines
it, SHALL be replaced with one U+FFFD, so the entry is kept and nothing fails.

#### Scenario: A value with a bad byte
- **WHEN** a TXT record holds the entry `n\xFFm=\xC3x`
- **THEN** the TXT record has one entry with key `n\u{FFFD}m` and value `\u{FFFD}x`

### Requirement: A scan with no service types returns at once
With an empty `ScanOptions::services`, the scan SHALL return an empty list at once, without binding
a socket and without sending a query.

#### Scenario: No service types
- **WHEN** `ScanOptions::services` is empty and the timeout is 5 s
- **THEN** the scan returns an empty list at once and binds no socket

### Requirement: AirPlay password flag
`airplay_password_required` SHALL read AirPlay `flags` as one hex number, with or without `0x`
or `0X` before it. It SHALL be true when bit `0x80` of the number is set and false when it is not. It
SHALL give no value when the device has no AirPlay service, when that service has no `flags`
value, and when the value is not a hex number that fits in 64 bits. It SHALL NOT read another
TXT value or another service.

#### Scenario: Password setting off
- **WHEN** AirPlay `flags` is `0x18644`
- **THEN** `airplay_password_required` gives false

#### Scenario: Password setting on
- **WHEN** AirPlay `flags` is `0x184c4`
- **THEN** `airplay_password_required` gives true

#### Scenario: No flags value
- **WHEN** the AirPlay service has no `flags` value
- **THEN** `airplay_password_required` gives no value

#### Scenario: Flags value that is not hex
- **WHEN** AirPlay `flags` is `0x8z`
- **THEN** `airplay_password_required` gives no value

#### Scenario: Only RAOP has the bit
- **WHEN** the device has no AirPlay service and RAOP `sf` is `0x184c4`
- **THEN** `airplay_password_required` gives no value

### Requirement: Pairing disabled flag
`pairing_disabled` SHALL read two values. AirPlay `acl`: `1` is true, `0` is false, another
text is no value. Companion `rpFl`: one hex number of at most 64 bits, with or without `0x` or
`0X` before it; bit `0x04` set is true, clear is false, another text is no value. The result
SHALL be the AirPlay value when it is true or false, else the Companion value. It SHALL NOT read
another TXT value or another service.

#### Scenario: Access for everyone
- **WHEN** AirPlay `acl` is `0` and Companion `rpFl` is `0x367A2`
- **THEN** `pairing_disabled` gives false

#### Scenario: Access for the same network
- **WHEN** AirPlay `acl` is `0` and Companion `rpFl` is `0x36782`
- **THEN** `pairing_disabled` gives false

#### Scenario: Access only for the home
- **WHEN** AirPlay `acl` is `1` and Companion `rpFl` is `0x367A6`
- **THEN** `pairing_disabled` gives true

#### Scenario: Only the AirPlay value is known
- **WHEN** the device has no Companion service and AirPlay `acl` is `1`
- **THEN** `pairing_disabled` gives true

#### Scenario: Only the Companion value is known
- **WHEN** the device has no AirPlay service and Companion `rpFl` is `0x36782`
- **THEN** `pairing_disabled` gives false

#### Scenario: The two values do not agree
- **WHEN** AirPlay `acl` is `0` and Companion `rpFl` is `0x367A6`
- **THEN** `pairing_disabled` gives false

#### Scenario: The two values do not agree the other way
- **WHEN** AirPlay `acl` is `1` and Companion `rpFl` is `0x36782`
- **THEN** `pairing_disabled` gives true

#### Scenario: The AirPlay value has an unknown form
- **WHEN** AirPlay `acl` is `2` and Companion `rpFl` is `0x367A6`
- **THEN** `pairing_disabled` gives true

#### Scenario: No value can be read
- **WHEN** AirPlay `acl` is `2` and the Companion service has no `rpFl` value
- **THEN** `pairing_disabled` gives no value

#### Scenario: A value of another service
- **WHEN** the device has only a RAOP service, with `acl` `1` and `rpFl` `0x367A6`
- **THEN** `pairing_disabled` gives no value
