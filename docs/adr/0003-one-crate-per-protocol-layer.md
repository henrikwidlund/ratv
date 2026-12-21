# ADR 0003 — One crate per protocol layer, turned on by features

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0002](0002-protocol-crates-are-sans-io.md), `build-features-and-platforms`, [change](../../openspec/changes/archive/2026-12-19-codecs-pairing-discovery/), [docs/ARCHITECTURE.md](../ARCHITECTURE.md), [crates/ratv/README.md](../../crates/ratv/README.md) "Features" and "Crates" |

## Context

Some users need only one protocol. A driver on a small ARM board may want Companion without the
mDNS scan, and a tool may want only MRP. The protocol layers also build on each other: OPACK,
TLV8 and plists are used by pairing, pairing is used by Companion and AirPlay, and MRP runs inside
the AirPlay data stream.

## Decision

**The workspace has seven library crates, one per layer:** `ratv-codec` (TLV8, OPACK, binary
plist), `ratv-hap` (pairing and encryption), `ratv-companion`, `ratv-airplay`, `ratv-mrp`,
`ratv-discovery`, and `ratv`, the public API that runs them.

**Features of `ratv` turn the optional crates on:** `companion` turns on `ratv-companion`, `mrp`
turns on `ratv-airplay` and `ratv-mrp`, `discovery` turns on `ratv-discovery`; `companion` and
`mrp` both turn on `ratv-codec`. `ratv-hap` is always used, because both protocols pair with it.
`ratv-hap` uses `ratv-codec`, so `ratv-codec` is always built too.

**Public items of the protocol crates are library API**, also when the `ratv` crate does not use
them, for example transient pair-setup in `ratv-hap` and `opack::decode_prefix` in `ratv-codec`.
They are kept, documented and tested like the rest of the API.

Reason: the README "Features" section names the use: "With one protocol, use `ratv::companion`
or `ratv::mrp` directly", and shows a small build for ARM boards with Companion only and no mDNS
scan. The features exist so that such a build compiles only the crates it needs.

Reason (reconstructed): why the split is one crate per layer, and not one crate with modules, is
not written down. The most likely reason, based on the layer graph in `docs/ARCHITECTURE.md`
"Components": each layer has its own dependencies (for example the Opus encoder only in
`ratv-mrp`, the X25519 and SRP code only in `ratv-hap`), and a crate boundary keeps a layer from
using the internals of another.

Reason for keeping unused public items public: this is a decision of the maintainer.

Reason for a short README in each crate: the maintainer chose it on 2026-11-24, over pointing
each crate to the root README, which crates.io would then show on the page of every crate.

## Consequences

- A build with one protocol compiles only the crates of that protocol, plus `ratv-hap` and
  `ratv-codec`.
- The combined handle and its types need both `companion` and `mrp`; the list is in
  `build-features-and-platforms`.
- Each crate has its own README, license files and crates.io metadata, and a release publishes
  all seven.
- A public item of a protocol crate can only be removed in a breaking release, also when `ratv`
  does not use it.
