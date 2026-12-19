# ADR 0019 — Features that fail on the device are not shipped

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0004](0004-bunatv-first-pyatv-second-the-device-decides.md), [ADR 0016](0016-siri-uses-companion-first.md), [ADR 0018](0018-scope-is-a-remote-control-with-a-display.md), `keys-and-touch`, `device-services`, `siri-voice-input`, [change](../../openspec/changes/archive/2026-12-19-remote-control/), [docs/mrp-virtual-touch.md](../mrp-virtual-touch.md), [crates/ratv/README.md](../../crates/ratv/README.md), `3c7fc00`, `7fc93da`, `22bfecc` |

## Context

The protocol references (bunatv, pyatv) and the `.proto` files describe many messages. A message
that exists in the protocol does not mean that tvOS acts on it. Several features from the
references were tried on Apple TV 4K devices:

- MRP virtual touch: `RegisterHidDeviceMessage` answers with error code 1 for every tested
  descriptor, and touch events without a registration do nothing. The results and the code are
  in `docs/mrp-virtual-touch.md` for tvOS 26.6.1 and 27.2.1. Commit `3c7fc00` added the newer
  result with the label tvOS 27.2; commit `7fc93da` corrected the label to 27.2.1.
- Next and previous episode (`NextInContext`, `PreviousInContext`): the Apple TV app lists them
  for a series, but the device does not answer and nothing happens.
- Add to library and the wish list (`AddNowPlayingItemToLibrary`, `AddTrackToWishList`,
  `RemoveTrackFromWishList`): the apps answer with handler status 404 and do not list them.
- Companion HID codes 20 and up: the device answers codes 20 to 40 and 89 to 105 with
  error 58822 ("Unsupported command"). No tested code above 19 worked, so `HidCommand` has only
  codes 1 to 19, and `Key` has no number keys.

The results for the episode commands, the library and wish list commands and the HID codes come
from maintainer device tests with no public record.

## Decision

**A feature that a real device does not perform is not in the library.** It is left out or removed,
also when the protocol references list it. When a later tvOS version may change this, the probe code
can stay in `docs/` with the test results, so the feature can be tested again. A feature comes back
only after a test on a device shows that it works. Three features that did not fully work on the
test device are kept: MRP Siri, `Key::PageUp` and `switch_account`.

Reason: this is a decision of the maintainer.

Reason (reconstructed): a call that the device ignores looks the same as a call that works, so
it would mislead callers.

Reason for keeping the page up key and `switch_account`: this is a decision of the maintainer.

Reason (reconstructed) for keeping MRP Siri: it worked on tvOS 26.6.1 (`crates/ratv/README.md`,
"Notes about the Apple TV").

## Consequences

- `AppleTv::swipe` and `tap` need Companion; there is no MRP fallback for touch.
- `Key` has the keys that the device accepts, and no number keys.
- New tvOS versions need a retest of the features that are left out, and of features that fail
  on one version. For example, MRP Siri voice input failed on tvOS 27.2 and 27.2.1 and
  works on 27.3 (commit `22bfecc`). The library kept it, with Companion first (ADR 0016).
- `Key::PageUp` stays, though it did nothing on the test device (`crates/ratv/README.md`), and
  `switch_account` stays, though it switched one time but not back on tvOS 26.6.1.
- `docs/mrp-virtual-touch.md` describes code that is not built. It must say so at the top, which
  it does.
