# ADR 0041 — Relative volume and fades wait for a device test

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted                                               |
| **Supersedes** | — (none)                                               |
| **Date**       | 2026-12-21                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0003](0003-one-crate-per-protocol-layer.md), [ADR 0018](0018-scope-is-a-remote-control-with-a-display.md), [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), `volume-and-outputs`, [AdjustVolumeMessage.proto](../../crates/ratv-mrp/proto/messages/audio/AdjustVolumeMessage.proto), [AudioFadeMessage.proto](../../crates/ratv-mrp/proto/messages/audio/AudioFadeMessage.proto) |

## Context

Volume is in the scope of the library
([ADR 0018](0018-scope-is-a-remote-control-with-a-display.md)): `AppleTv::set_volume` sets an
absolute value, and the volume keys step it. MRP also has messages to change the volume by a
relative amount (`AdjustVolumeMessage`) and to fade the audio (`AudioFadeMessage`). `AppleTv` does
not send them. The `ratv-mrp` crate can encode them; its public items are library API
([ADR 0003](0003-one-crate-per-protocol-layer.md)).

## Decision

`AppleTv` does not offer relative volume or fades for now. They can be added when a test on a
real Apple TV shows that they work.

Reason: on 2026-12-04 the maintainer chose to drop them from open work ("mark as rejected so nobody
propose it again. You can ask for it later as new work."). The maintainer's test setup could not
test them then (maintainer, 2026-12-21). On 2026-12-21 the maintainer chose to try them in a device
test.

## Consequences

- A caller of `AppleTv` changes the volume with `set_volume` or the volume keys.
- A device test of these messages is planned. If it shows that they work, a new change can add them,
  and a new ADR supersedes this one.
