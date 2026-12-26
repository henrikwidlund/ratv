# Proposal

## Why

The iPhone remote has a captions button that turns the captions of the playing item on or off.
ratv has no call for it. Over MRP a caller can turn subtitles off (`disable_subtitles`) or pick
a subtitle language, but there is no simple "on or off" call, and no call at all for a handle
that has only Companion. The maintainer chose on 2026-12-24 to add the captions toggle, in the
form that the iPhone remote sends
([ADR 0045](../../../docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md)).

## What Changes

Companion only. MRP does not change. `disable_subtitles` and the language calls do not change.

- New `companion::Client::toggle_captions` and `AppleTv::toggle_captions`. The call sends what
  the captions button of the iPhone remote sends:
  - To a device whose `_systemInfo` answer has the source version (`_sv`) "600.20" or later, no
    source version, or one that cannot be read: the request `ToggleCaptions` with
    `CaptionsEnabled` as the string "YES" or "NO". The value is the opposite of
    `captions_enabled` of the Companion now playing value.
  - To an older device: media control command 13 (set caption setting) with the caption setting
    4 (toggle), in the media control form of the connection (`MediaControlCommand` with
    `MediaCaptionSetting`, or `_mcc` with `_mcs`).
- New `Error::CaptionsUnknown`: the device did not say whether captions are on, so the request
  `ToggleCaptions` was not sent. The iPhone remote ignores the button in this case.
- New in `ratv-companion`: the message `ToggleCaptions`, the type `CaptionSetting`, the command
  `MediaControl::SetCaptionSettings`, and a reader for the source version of a `_systemInfo`
  answer.
- **BREAKING** (`ratv-companion`, and its re-export `ratv::companion::MediaControl`):
  `MediaControl` gets the variant `SetCaptionSettings`. Code that matches every variant does not
  compile.

Kept differences from the iPhone remote, decided by the maintainer on 2026-12-24 (design.md D6
and D7):

- The iPhone reads the caption setting of an older device with media control command 12, at
  start and after each toggle, to draw its button. ratv does not send command 12 by itself.
- The iPhone changes its own copy of the caption state before it sends `ToggleCaptions`. ratv
  changes `captions_enabled` only when the device sends a now playing event.

Non-goals:

- A call that sets captions on or off to a given state, or that sets a caption setting other
  than "toggle". A caller can send `MediaControl::SetCaptionSettings` with `media`.
- A public value for the caption setting of older devices (the answer to command 12).
- `hasValidCaptionOptions` of the now playing info, which the iPhone reads.
- A fallback to MRP.

Protocol messages: Companion `ToggleCaptions` (request, key `CaptionsEnabled`),
`MediaControlCommand` (keys `MediaControlCommand` and `MediaCaptionSetting`), `_mcc` (key
`_mcs`), `_systemInfo` (key `_sv` of the answer) and the `NowPlayingInfo` event (key
`captionsEnabled`).

Source: a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore, TVRemoteUI) and of
the names in tvOS 27.3.1 (AppleTV18,1, build 24K330: tvremoted). No capture of an iPhone exists.
Two probes on an Apple TV with tvOS 27.3 on 2026-12-24 showed `_sv` "715.2" in the `_systemInfo`
answer. They also showed that the device answers `ToggleCaptions` "YES" and "NO" with an empty
content, that "YES" turns captions on and "NO" turns them off, and that a now playing event with
the new state follows about 0.6 s after the answer.

Three points of the choice by source version are assumed, because the code read does not show them:
that the iPhone compares `_sv` of the `_systemInfo` answer, how it compares two versions, and that
a value that cannot be read counts as no source version (design.md D2). The change is tested on
a real Apple TV with tvOS 27.3. No device with an older tvOS is at hand.

A probe on the same device on 2026-12-26 (tasks.md, phase 2) showed: the device follows the
string, so a string equal to the present state changes nothing; on the Home Screen
`ToggleCaptions` is answered and does nothing; command 13 with the setting 4 is answered and
does not toggle captions on tvOS 27.3. Not known: whether command 13 toggles on a device with a
source version before "600.20", and how such a device answers `ToggleCaptions`. The maintainer
decided on 2026-12-26 to ship the form of older devices as the iPhone sends it, named as not
tested (design.md D4).

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `playback-control`: the new call `toggle_captions`, the form for each device, the caption
  state it reads, media control command 13, the new messages of the protocol crate.
- `apple-tv-handle`: `toggle_captions` uses Companion only and reads the Companion caption
  state.
- `error-model`: new `Error::CaptionsUnknown`; `is_not_sent` is true for it.

## Impact

- Code: `crates/ratv-companion/src/message.rs`, `crates/ratv/src/companion/client.rs`,
  `crates/ratv/src/companion/mod.rs` (re-export of `CaptionSetting`),
  `crates/ratv/src/apple_tv.rs`, `crates/ratv/src/error.rs`.
- Tests: `crates/ratv/tests/companion.rs`, `crates/ratv/tests/both.rs`,
  `crates/ratv/tests/support/companion_device.rs` (the fake device answers `ToggleCaptions` and
  command 13, and can send a source version), the unit tests in the files above,
  `fuzz/fuzz_targets/companion.rs`.
- Examples: a new probe `crates/ratv/examples/captions_probe.rs`; a `captions` command in
  `crates/ratv/examples/remote.rs`.
- Docs: rustdoc, `crates/ratv/README.md` (`README.md` is a link to it), `CHANGELOG.md`. The
  "Not supported" list of the README also gets the two features of the iPhone remote that it
  does not name yet: game controller input and Find My Remote.
- No new ADR.
- Callers: code that matches every variant of `MediaControl` does not compile.
