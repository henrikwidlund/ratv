# Proposal

## Why

The Siri hold of ratv over Companion does not send what the iPhone remote sends. The iPhone holds
the Siri key (`_hidC` 10) around the Siri session, starts to send audio without a wait for the
answer to `_siriStart`, and sends the level of the microphone with each audio event. ratv sends
only the Siri session, waits for the answer, and sends a fixed level. The maintainer chose on
2026-12-23 to send what the iPhone sends, for protocol correctness
([ADR 0044](../../../docs/adr/0044-companion-siri-follows-the-iphone-remote.md)).

The work started with a user report: with the "Siri AI" setting on (US region, tvOS 27.3 and
27.3.1), a Siri hold with a text field in focus opens Siri and does not dictate. It is not known
if this change fixes that report. Only a device with Siri AI can show it.

## What Changes

Companion only. MRP Siri does not change.

- `start_siri` sends the Siri key first: `_hidC` 10 with `_hBtS` 0, then `_hidC` 10 with `_hBtS` 1,
  and then `_siriStart`. The release is `_hidC` 10 with `_hBtS` 2 and then `_siriStop`.
- `start_siri` does not wait for the answer to `_siriStart`. An error answer shows in the next
  `send`, `push_pcm` or `finish`.
- `_vtDurMs` and `_vtTwoShotSec` are sent as 64-bit floats, not as integers.
- `SiriOptions::ptt_flags` sends only `_pttEligible` as boolean true. It sent `_isVT` 0 and
  `_pttEligible` 1 as integers, which no Apple sender does.
- Each `_siA` event carries a level as a 32-bit float. `push_pcm` measures it from the PCM. New
  `Siri::set_gain` gives the level for packets of `Siri::send`.
- `start_siri` fails with the new `Error::SiriAsleep` when Companion reported that the device is
  asleep. It presses and releases the Siri key and sends no `_siriStart`, as the iPhone does.
- A Menu key over the same Companion connection ends the Siri session: `_siriStop` is sent before
  the key.
- The connect sends `FetchSiriStatus` and reads the Siri setting from its answer.
- New `ratv_companion::message::HidClick` (`_hBtS` 0), `FetchSiriStatus` and a reader for its
  answer; new `ratv_codec` OPACK writer for a 32-bit float.

Not in this change, see Open Questions in design.md: the answer to `_siriEndpoint`. The iPhone has
no handler for it. ratv answers it and stops the audio.

- **BREAKING** (`ratv-companion` only): `SiriAudio` gets the public field `gain`.

Not a breaking change of the public API of `ratv`. The behavior of `start_siri` changes: a start
error comes later.

Protocol messages: Companion `_hidC`, `_siriStart`, `_siriStop`, `_siA`, `FetchSiriStatus`, the
`SystemStatus` and `TVSystemStatus` events and `FetchAttentionState` (the attention state). Source:
a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteUI, TVRemoteCore, Rapport) and tvOS
27.3.1 (AppleTV18,1, build 24K330: rapportd, PineBoard). It must be checked on a real Apple TV with
tvOS 27.3.1; tasks.md has the test.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `siri-voice-input`: the Companion start and release hold the Siri key; the start does not wait;
  number types; the level of each audio event; no Siri while asleep; Menu ends the session.
- `companion-connection`: the connect also sends `FetchSiriStatus`.
- `device-services`: `siri_enabled` reads the answer to `FetchSiriStatus` first.
- `error-model`: new `Error::SiriAsleep`.
- `wire-codecs`: the OPACK encoder writes 32-bit floats.

## Impact

- Code: `crates/ratv/src/companion/siri.rs`, `crates/ratv/src/companion/client.rs` (connect
  fetch, Menu rule, a request whose answer is read later), `crates/ratv/src/siri.rs` and
  `crates/ratv/src/apple_tv.rs` (`set_gain`, docs), `crates/ratv/src/error.rs`,
  `crates/ratv-companion/src/message.rs`, `crates/ratv-codec/src/opack.rs`.
- Tests: `crates/ratv/tests/companion.rs`, `crates/ratv/tests/both.rs`,
  `crates/ratv/tests/logs.rs`, `crates/ratv/tests/support/companion_device.rs`,
  `fuzz/fuzz_targets/companion.rs`, unit tests in the files above, the allocation
  tests of the Siri send.
- Docs: rustdoc, `README.md` notes about Siri, `docs/ARCHITECTURE.md` if it names the Siri
  messages, `CHANGELOG.md`.
- New ADR 0044.
