# ADR 0005 — Data from the device is untrusted; every parser bounds its work and never panics

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0002](0002-protocol-crates-are-sans-io.md), [ADR 0006](0006-parsers-are-fuzzed.md), `wire-codecs`, `device-discovery`, [change](../../openspec/changes/archive/2026-12-19-codecs-pairing-discovery/), [CHANGELOG.md](../../CHANGELOG.md) "Protocol crates", `42ed0d8`, `8895b0c`, `e055c7e`, `4c3785f`, `cc6e22a`, `71e026d` |

## Context

The library parses everything that comes from the network: mDNS answers from any host on the
link, pairing messages, Companion frames with OPACK, AirPlay messages with binary plists, MRP
protobufs and keyed archives inside them. A buggy device, a new tvOS version or another host on
the network can send data that is wrong, very large, or built so that a small input causes much
work. Some formats make that easy: a binary plist or an OPACK message can reference one object
many times, and an mDNS answer can name many instances.

The README names ARM boards as hosts (`crates/ratv/README.md` "Supported devices" and
"Features"). On such a host, a panic, a hang or a sudden large use of memory stops the remote
control.

## Decision

**Every parser of device data treats the data as untrusted. It returns a typed error for bad
input, never panics, and bounds the work and the memory that the input can cause.** The bounds
grow with the input size or are fixed numbers. Examples at the time of this ADR:

- Binary plist: at most 100 000 values per decode, counted per reference, and nesting at
  most 32 (both since `42ed0d8`); string bytes at most 16 times the input size, at least 64 KiB
  (`8895b0c`); limited container capacity (`e055c7e`).
- OPACK: nesting at most 32; a string reference reuses the text checked at the first visit
  (`8895b0c`).
- mDNS: the `Collector` keeps at most 1024 instances, 1024 hosts and 16 addresses per host
  (`e055c7e`); follow-up queries are at most 1200 bytes (`4c3785f`); DNS names at most 255 bytes
  and 64 compression pointers (since `42ed0d8`); records with TTL 0 are not used (`cc6e22a`).
- AirPlay: an HTTP head is at most 16 KiB and a body at most 1 MiB, and a data stream message at
  most 4 MiB (`crates/ratv-airplay/src/http.rs`, `crates/ratv-airplay/src/datastream.rs`).
- Values: numbers that are not finite are dropped, volume levels are limited
  to 0.0 to 1.0 (`71e026d`, "Values from the device").

A new parser, or a change to one, states its bounds and what happens when they are passed.

Reason (reconstructed): no commit or doc states the threat in one place. The limits came in a
series of hardening commits: "Limit decode work for shared plist and OPACK strings" (`8895b0c`),
"Cap discovery Collector and check OPACK counts" (`e055c7e`), "Harden discovery, pairing secrets
and frame sizes" (`cc6e22a`) and "Harden connection state, Siri, volume and discovery after
audit" (`71e026d`). The most likely reason, based on these commits: the library must keep a
remote control working, whatever a device or another host on the network sends.

## Consequences

- Most limits are named constants. Unit tests and fuzz targets check the limits
  ([ADR 0006](0006-parsers-are-fuzzed.md)).
- A valid but very large message can be refused.
- A decoder that passes a limit returns a typed error (binary plist, OPACK, HTTP, data stream,
  Companion frames). Other bounds drop data without an error: the discovery `Collector` and the log
  text of `ratv_mrp::Fields` (see `logging-and-privacy`) drop data past their limits, so a device
  past the instance limit is not found.
- Decoders that borrow from the input keep allocations low, so the bounds cost little on the
  normal path.
