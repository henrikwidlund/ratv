# ADR 0047 — The kept key with no effect was code 18, the Mute key

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted, supersedes part of ADR-0019                               |
| **Supersedes** | [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), only the `Key::PageUp` part: the entry `Key::PageUp` in the list of kept features, and the consequence that `Key::PageUp` stays though it did nothing |
| **Date**       | 2026-12-25                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), [ADR 0045](0045-the-companion-connection-follows-the-iphone-remote.md), `keys-and-touch`, change `keys-as-iphone-remote`, [crates/ratv/README.md](../../crates/ratv/README.md) |

## Context

ADR 0019 keeps three features that did not fully work on the test device. One of them is
`Key::PageUp`: its Consequences say that `Key::PageUp` stays, "though it did nothing on the test
device".

When ADR 0019 was written, `Key::PageUp` sent the Companion key code 18. Apple names code 18
Mute, and names code 15 Page Up (ADR 0045, Context). The change `keys-as-iphone-remote` gives the
codes Apple's names: `Key::PageUp` sends code 15, and code 18 is `Key::Mute`.

So the result "did nothing" belongs to code 18, not to the key that is named `Key::PageUp` after
that change. A later test also gave another result for code 18: on the test device with
tvOS 27.3, code 18 muted the content (2026-12-24).

## Decision

**The `Key::PageUp` part of ADR 0019 is out of date and is not in force.** The key that it kept
is code 18, which is `Key::Mute`. Code 18 muted the content on the test device with tvOS 27.3,
so it is not a feature that did not work.

The list of kept features of ADR 0019 that did not fully work has two entries: MRP Siri and
`switch_account`.

Whether a key with no visible effect in a device test stays is decided by
[ADR 0045](0045-the-companion-connection-follows-the-iphone-remote.md). That rule covers the
keys of the codes 15, 16, 18 and 19.

Reason: a decision of the maintainer (2026-12-25). An accepted ADR is not edited, and ADR 0045
supersedes nothing, so the out-of-date part of ADR 0019 needs its own record.

## Consequences

- The rest of ADR 0019 stays in force, also its rule that a feature that a real device does not
  perform is not in the library.
- `crates/ratv/README.md` names the device result of each of the codes 15, 16, 18 and 19 under
  the name that Apple gives the code.
- A reader of ADR 0019 must read this ADR for `Key::PageUp`.
