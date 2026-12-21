# ADR 0004 — Protocol research reads bunatv first, then pyatv; a real device decides

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0023](0023-tvos-quirks-are-handled-only-with-device-evidence.md), [ADR 0029](0029-ship-the-bunatv-license-with-ratv-mrp.md), `wire-codecs`, `hap-pairing`, [change](../../openspec/changes/archive/2026-12-19-codecs-pairing-discovery/), [CONTRIBUTING.md](../../CONTRIBUTING.md) "Testing with real devices", [crates/ratv/README.md](../../crates/ratv/README.md) "Credits", [crates/ratv-mrp/README.md](../../crates/ratv-mrp/README.md), [crates/ratv-mrp/LICENSE-MIT-bunatv](../../crates/ratv-mrp/LICENSE-MIT-bunatv), [bunatv README](https://github.com/JarekToro/bunatv), `b3537ec`, `cab2307`, `dba24eb`, `eb855fe` |

## Context

Apple does not publish the Companion, MRP or AirPlay 2 remote control protocols. Two open source
projects describe them:

- **bunatv**: a newer TypeScript library. Its
  [README](https://github.com/JarekToro/bunatv) says that its core MRP protobuf definitions were
  imported from pyatv, and that many more MRP messages were found by analysis of Apple frameworks.
  The `.proto` files in `crates/ratv-mrp/proto` come from it.
- **pyatv**: an older Python library. The bunatv README calls it mature and says that it covers
  more than bunatv does.

The two sources do not always agree, and both can be behind a new tvOS version. Examples from the
history: `b3537ec` ports two pyatv fixes (artwork sizes, and the active app when tvOS 27.2 does not
always send the client message). `cab2307` adds three `DeviceInfo` fields that tvOS 27.3 writes;
their numbers and types come from Apple's MediaRemote framework, not from bunatv. `dba24eb` changes
the OPACK integer width, because tvOS reads one-byte integers as signed, which made swipes on the
device jump back.

## Decision

**Protocol research reads bunatv first, then pyatv**, for every Companion, MRP and AirPlay
detail.

**When they disagree, or when neither has the answer, a test on a real Apple TV decides.** The
result goes in the code, a test, and where it matters, the README notes about the Apple TV or
about apps.

Reason: the README "Credits" lists bunatv as the "main protocol reference", pyatv as the "second
protocol reference", and then "Our own tests on Apple TV devices". `CONTRIBUTING.md` "Testing with
real devices" says: "If your change affects how the library talks to the device, test it with a
real Apple TV."

Reason for bunatv first: a maintainer note of 2026-10-30 says that bunatv is newer and its MRP
messages come from work on Apple frameworks, while pyatv is older but tested by many users and has
fixes that bunatv lacks (for example the tvOS 26 `TVRCSessionStart` fix, pyatv PR #2855). The bunatv
README also says that pyatv covers more features. So bunatv likely has the most complete list of
messages and fields, while pyatv covers more device quirks.

## Consequences

- MRP messages follow the bunatv `.proto` files. A field that tvOS adds is added to them by hand,
  with a comment in the `.proto` file that says where it comes from (for example
  `crates/ratv-mrp/proto/messages/device/DeviceInfoMessage.proto`).
  `crates/ratv-mrp/proto/README.md` says that such comments mark these fields.
- A pyatv fix is ported with a note in the commit message, as in `b3537ec`.
- The credentials text format is the one pyatv uses, so credentials can be shared with it.
- A behavior that only a real device shows needs a test on a real Apple TV before it is handled
  (ADR 0023). The contributor can run the test in any way, but must run it and check the results. A
  change that alters how the library talks to the device names the Apple TV model and tvOS version
  it was tested with (`CONTRIBUTING.md` "Testing with real devices").
- `crates/ratv-mrp` ships the bunatv MIT license (`eb855fe`, ADR 0029).
