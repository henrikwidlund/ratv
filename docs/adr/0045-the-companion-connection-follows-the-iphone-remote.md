# ADR 0045 — The Companion connection follows the iPhone remote in every part

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-24                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0004](0004-bunatv-first-pyatv-second-the-device-decides.md), [ADR 0018](0018-scope-is-a-remote-control-with-a-display.md), [ADR 0019](0019-features-that-fail-on-the-device-are-not-shipped.md), [ADR 0039](0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md), [ADR 0044](0044-companion-siri-follows-the-iphone-remote.md), `companion-connection`, `connection-lifecycle`, `keys-and-touch`, `device-services`, `playback-control`, `volume-and-outputs`, changes `companion-session-as-iphone-remote`, `keys-as-iphone-remote`, `touch-as-iphone-remote`, `text-input-as-iphone-remote`, `media-control-as-iphone-remote`, `apps-as-iphone-remote`, `captions-toggle` |

## Context

[ADR 0044](0044-companion-siri-follows-the-iphone-remote.md) decided that Siri over Companion
sends what the iPhone remote sends. It covers only Siri.

On 2026-12-24 the rest of the Companion code of the iPhone remote was read (iOS 27.3.1:
TVRemoteUI, TVRemoteCore, Rapport, RemoteTextInput) and compared with ratv, together with the
code of tvOS 27.3.1 (rapportd, tvremoted). The read found differences in every part: the start
order, the message envelope, the close, the keys, touch, text input, media control and apps. One
of them is a bug: ratv names the key codes 15, 16, 18 and 19 in another way than Apple, so
`Key::PageUp` sends the Mute key and `Key::PageDown` sends the Power key.

The Apple TV is built and tested against the iPhone remote. A message that only ratv sends, or
an order that only ratv uses, can stop working with any tvOS update.

## Decision

**Over Companion, ratv sends what the iPhone remote sends, in every part of the connection: the
same messages, in the same order, with the same keys and value types, as far as the iOS code
shows it.** ratv also reads what the iPhone remote reads, where a part needs it. This widens
ADR 0044 from Siri to the whole Companion connection. ADR 0044 stays in force for Siri, and its
rules hold here too:

- A difference that the iOS code shows is removed, also when no device shows a fault from it.
- The iOS code is a source next to bunatv, pyatv and device tests (ADR 0004). A real Apple TV
  still decides: each such change is tested on a real device, and a part that fails there is not
  shipped (ADR 0019).
- The maintainer can keep a difference for a stated reason. The change that keeps it names the
  difference and the reason.
- This is not a quirk rule of ADR 0039: it does not change or correct data from the device. It
  changes what ratv sends.

More rules:

- **The work is done part by part.** Each part (the session, keys, touch, text input, media
  control, apps) is its own change. A change is implemented, tested on a real device and
  archived before the next one starts.
- **Older tvOS versions keep working.** When the iPhone uses a newer message name and falls back
  to an older one, ratv does the same. When ratv has an older form that worked and the newer form
  is refused by the device, ratv can fall back to the older form. The change says where a fallback
  is used. Where it uses none, the device test on the oldest tvOS version that is available
  decides, and a form that a device refuses is not shipped (ADR 0019).
- **A value that the code read does not show stays as it is.** ratv does not guess a value of the
  iPhone, for example a flag set of `_systemInfo`. The change names each such value.
- **A message that only ratv sends stays.** The maintainer decided on 2026-12-24 to keep the
  messages that ratv sends and the iPhone remote does not send, for example the `_mcc` get and
  set volume commands, the account requests and the `SystemStatus` registration. One is
  removed: the `_siriEndpoint` registration. It stays out also when the device then does not
  send the request anymore, because the iPhone remote does not get that request either.
- **This ADR adds no feature.** What the library offers is decided by its scope (ADR 0018) and
  by the maintainer. A message of the iPhone remote that belongs to a feature the library does
  not have is not sent, for example the Siri Remote and Top Shelf messages of the start. A
  feature that the maintainer adds later, for example the captions toggle, sends what the
  iPhone remote sends for it.
- **A key that shows no effect in the device test stays.** The iPhone remote shows some keys
  only in some states, so a test with no visible effect does not prove that the key never
  works. The README names the result of the test. A part that the device answers with an error,
  or that breaks something that worked, is not shipped (ADR 0019).
- **Public names follow Apple's names where a name of ratv has another meaning.** Breaking
  changes for this are allowed until the first stable release.

Reason: a decision of the maintainer (2026-12-24: do what the iPhone remote does, in each part
where the code read found a difference). The rule of ADR 0044 gave a Siri hold that works as
before and is closer to the iPhone; the maintainer wants the same for the rest.

## Consequences

- A connect and a close send more messages than before, in a fixed order.
- Some public names change to Apple's meaning, which breaks callers (the key codes 15, 16, 18
  and 19, the touch phases).
- The source of each detail is a code read of one iOS version. The change that uses it names the
  iOS version and build, the evidence for each row, and what was not read.
- A part that has a fallback is tested with the newer and with the older form.
- Between two of the changes, the connection follows the iPhone remote in some parts and not yet
  in others. Each change names what it leaves as it is.
- When a later iOS version changes a sequence, ratv follows only after a new read and a device
  test.
