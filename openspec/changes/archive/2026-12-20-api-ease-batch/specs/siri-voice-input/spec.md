# Spec Delta

## MODIFIED Requirements

### Requirement: Each send takes the packet in the form its protocol keeps
`companion::Siri::send` SHALL take a `&[u8]` and copy the packet into one buffer with the other
packets that are not sent yet. `mrp::Siri::send` SHALL take `impl Into<Bytes>` and keep the packet
without a copy. `ratv::Siri::send` SHALL take a `&[u8]`.

#### Scenario: MRP packet as Bytes
- **WHEN** a caller passes a `Bytes` packet to `mrp::Siri::send`
- **THEN** the library keeps that packet without a copy until it is sent

## ADDED Requirements

### Requirement: Allocations of the handle Siri send
Over Companion, `ratv::Siri::send` SHALL pass the slice to `companion::Siri::send`, and a send
that sends no event SHALL NOT allocate once the buffers have grown. Over MRP, it SHALL copy the
packet into a new `Bytes`: a send SHALL allocate twice, for the copy and for its reference count.

#### Scenario: Companion packets between events
- **WHEN** a caller sends the first to the fourth packet after an event over Companion
- **THEN** none of these sends allocates

#### Scenario: MRP packet
- **WHEN** a caller sends a packet over MRP while the device records
- **THEN** the send allocates twice, for the copy and its reference count
