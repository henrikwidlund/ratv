# ADR 0040 — Public values are typed; types that can grow are non-exhaustive

|                |                                                        |
| -------------- | ------------------------------------------------------ |
| **Status**     | Accepted                                               |
| **Supersedes** | — (none)                                               |
| **Date**       | 2026-12-21                                             |
| **Deciders**   | `@henrikwidlund`                                       |
| **Related**    | [ADR 0002](0002-protocol-crates-are-sans-io.md), [ADR 0013](0013-mrp-code-is-generated-and-committed.md), [ADR 0015](0015-errors-are-typed.md), `apple-tv-handle`, `siri-voice-input`, `92872ec`, `f196ef2` |

## Context

Callers of `ratv` pass values in and read values out: protocols, arguments, playback states,
flags. A value passed as text or as a raw number can take any value, and callers must know the
valid ones from the docs. When the library changes such a text, callers that compare it break
without a compile error.

`92872ec` replaced error text with typed fields (`Protocol`, `Argument`), because callers had to
match these errors by text. `f196ef2` typed the `MediaControlFlags` constants, because they were
`u32`, so `contains` took any `u32`.

## Decision

These rules hold for the public API of every crate in the workspace.

- A public value with a fixed set of meanings is a type: an enum, or a newtype with typed
  constants. It is not a string or a raw integer. A newtype of a protocol crate may keep its raw
  field public (for example `FrameType(pub u8)`), so that it can hold a wire value that has no
  constant.
- A public struct or enum that is likely to get new fields or cases is `#[non_exhaustive]`, so the
  addition is not a breaking change. Some specs name this for their types (for example the
  specs `apple-tv-handle` and `siri-voice-input`).
- Errors follow the same rule ([ADR 0015](0015-errors-are-typed.md)) for values that a caller
  acts on. Text only for people may stay a string, for example the message name in
  `Error::NoAnswer` and `Error::SendTimeout`.
- A code or a flag set that the device sends may stay a raw integer while most of its values are not
  known from a device, also when the library checks one known value (for example `handler_status`
  404). Once its meaning is known, it becomes a newtype in its protocol crate, with typed constants
  and a public raw field, like `MediaControlFlags`. Examples of raw values: `capabilities` in
  `ratv_mrp::Volume`, and the codes `send_error` and `handler_status` in `Error::CommandFailed` (the
  variant is typed, ADR 0015). Most values of these codes have not been seen on a device.
- Two more kinds of code may keep raw values. Generated protobuf code in `ratv_mrp::proto` follows
  prost, which writes enum fields as `i32`
  ([ADR 0013](0013-mrp-code-is-generated-and-committed.md)). Wire tags and keys in the protocol
  crates mirror the wire format, for example the TLV8 tags in `ratv_codec::tlv8::tag` (raw `u8`)
  and the Companion event names in `ratv_companion::message::event` (`&str`).
- Request and message structs of the protocol crates mirror the wire format, and `ratv` builds
  them with struct literals (for example `ratv_companion::message::SystemInfo`), so they are not
  `#[non_exhaustive]`.

Reason: the maintainer (2026-11-29), after a string was replaced by a type for shuffle and repeat:
strings "probably should be avoided to prevent drift", and a type is "easier to reason about". For
`#[non_exhaustive]`, the maintainer chose on 2026-12-04 to mark `Siri` and `Endpoints`: "New
endpoint or Siri path later is no break."

Reason for raw values until the meaning is known: the meaning of the volume `capabilities` flags was
never tested on a device (maintainer, 2026-12-21). The same day the maintainer chose that a code or
flag set from the device becomes a type once its meaning is known. The maintainer also chose that
one known value, such as `handler_status` 404, does not make the whole code known.

Reason for text in errors: the maintainer chose to keep the message names in `NoAnswer` and
`SendTimeout` as strings (a maintainer note of 2026-11-29). Reason (reconstructed): a caller does
not act on them; they are only for people.

Alternatives considered:

- **Strings or raw numbers with documented values.** Rejected: strings can drift (the
  maintainer's words above). Rejected (reconstructed), also: the compiler does not check them, and
  the documented set can drift from the code.

## Consequences

- A change from a string or raw number to a type is a breaking change; breaking changes are
  allowed until the first stable release, with approval (AGENTS.md).
- A caller cannot build a `#[non_exhaustive]` struct with a literal, and must match a
  `#[non_exhaustive]` enum with a wildcard arm.
- A public type that is not `#[non_exhaustive]` and has public fields or cases needs a breaking
  release to grow.
- Some public enums of the protocol crates are not `#[non_exhaustive]` yet (for example
  `MessageType` and `HidCommand` in `ratv-companion`). Each one that is likely to grow gets the
  attribute in later work, as a breaking change.
