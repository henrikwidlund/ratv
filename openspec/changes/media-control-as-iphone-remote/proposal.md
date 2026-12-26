# Proposal

## Why

Over Companion, ratv sends media control in another form than the iPhone remote. A code read of
iOS 27.3.1 and tvOS 27.3.1 on 2026-12-24 shows that the iPhone remote first asks the device for
its media control status (`FetchMediaControlStatus`) and then sends commands as
`MediaControlCommand`. It uses the older names `_mcc` and `_iMC` only when the device does not
know the fetch. ratv always uses the older names.

The Apple TV is built and tested against the iPhone remote. A form that only older clients use
can stop working with any tvOS update. The maintainer's rule is to send what the iPhone remote
sends
([ADR 0045](../../../docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md)). On
2026-12-24 the maintainer decided to follow the iPhone here and to check the result on a real
Apple TV as the last step before the commit.

## What Changes

Companion only. MRP does not change. No public item of `ratv` changes its signature.

Two names are used in this change. The **status form** is the form with
`FetchMediaControlStatus`, `MediaControlStatus` and `MediaControlCommand`. The **legacy form** is
the form with `_mcc` and `_iMC`.

- **The connect asks for the media control status.** It registers the event
  `MediaControlStatus` and sends the request `FetchMediaControlStatus`. The answer sets the
  media control form of the connection, one time:
  - answered without an error: the status form;
  - answered with an error: the legacy form, as the iPhone remote does;
  - not answered within the connect step limit: the legacy form too.

  In the legacy form the library then registers `_iMC`. Behavior change for such a device,
  for example with an older tvOS: the first flags can come after `connect` returned, as an
  `Event::MediaControl`, so `media_controls` can be `None` right after `connect`. At commit
  `3be1bcb` the flags are usually there when `connect` returns.
- **Commands.** In the status form, `media`, `volume` and `set_volume` send
  `MediaControlCommand` with the keys `MediaControlCommand`, `MessageKeySkipSeconds` and
  `MessageKeyVolume`. The command numbers 1 to 12 are the same in both forms. In the legacy
  form they send `_mcc`, as today. A command that fails is not sent again in the other form.
- **Flags.** In the status form, `media_controls` and `Event::MediaControl` come from the
  answer to the fetch and from each `MediaControlStatus` event. In the legacy form they come
  from `_iMC`, as today. An event of the other form is ignored, so one change on the device
  gives one `Event::MediaControl`.
- **`refresh`.** It asks for the flags in the form in use: with `FetchMediaControlStatus`, or
  with the `_iMC` registration as today. It still does not wait for the flags.
- **`ratv-companion`.** New message types `FetchMediaControlStatus` and `MediaControlCommand`,
  and the new reader `media_control_status`. `volume_response` reads `MessageKeyVolume`, else
  `_vol`. Behavior change: `Event::parse` reads a `MediaControlStatus` event as
  `Event::MediaControl`; at commit `3be1bcb` it returns `None` for it.

Kept difference: the iPhone remote never sends the volume commands 5 (`GetVolume`) and 6
(`SetVolume`). The maintainer decided that ratv keeps them. They follow the form of the
connection.

Non-goals:

- The captions toggle (the request `ToggleCaptions`, media command 13, and the caption setting
  in `MediaCaptionSetting` or `_mcs`). It is its own change, `captions-toggle`, which builds on
  this one.
- The order of the other start messages, the form of the `_interest` messages, the set of the
  other registered events, and the close sequence. They belong to the change
  `companion-session-as-iphone-remote`. This change adds only the media control parts
  (design.md, "Order").
- The routing between MRP and Companion (ADR 0020). `AppleTv` still picks the protocol as
  today; only the form of the Companion message changes.
- A skip to the start of the item (the iPhone sends command 7 with -9999999.0 for that button).
  ratv has no such call.
- The Mute key (`_hidC` 18). It belongs to the change `keys-as-iphone-remote`.
- All MRP differences.

Protocol messages: Companion `FetchMediaControlStatus`, `MediaControlCommand`, `_mcc`,
`_interest`, and the events `MediaControlStatus` and `_iMC`.

Source: a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore, Rapport) and
tvOS 27.3.1 (AppleTV18,1, build 24K330: rapportd, tvremoted). No capture of an iPhone exists. A
message log of a device with tvOS 27.2.1 shows that the device sends `MediaControlStatus` with
each `_iMC`. A probe on a real Apple TV with tvOS 27.3 on 2026-12-24 shows that the device
answers `FetchMediaControlStatus` with the flags in `MediaControlFlags`, sends a
`MediaControlStatus` event with the same flags after each `_iMC` that reports a change (not
after the `_iMC` that answers a registration), plays and pauses on the
commands 1 and 2, and answers command 5 with `MessageKeyVolume`. It is not known whether older
tvOS versions answer the fetch. The change must be tested on a real Apple TV with tvOS 27.3 or
later, and on the oldest tvOS version at hand for the fallback (the library is also used with
tvOS 26). design.md says what happens when a part fails there.

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `playback-control`: the Companion media control uses the status form, with the legacy form
  (`_mcc`) as fallback; the form is set at connect; a command has no fallback of its own.
- `volume-and-outputs`: the Companion volume messages follow the form; `volume_response` reads
  both volume keys.
- `device-services`: the source of the media control flags; only the form in use gives flags;
  a fetch answer with flags counts as a flags event; flags events before the form is set; the
  readers of the protocol crate.
- `apple-tv-handle`: how `refresh` asks for the media control flags in each form.
- `companion-connection`: the `MediaControlStatus` registration and `FetchMediaControlStatus`
  are start messages; the `_iMC` registration is made only in the legacy form and is optional;
  the close removes `MediaControlStatus`, and `_iMC` in the legacy form.
- `connection-lifecycle`: the close after a connect that failed at a start request removes the
  media control registrations of the form.
- `logging-and-privacy`: a media control event of the form that is not in use is not logged as
  unknown.

## Impact

- Code: `crates/ratv-companion/src/message.rs`, `crates/ratv/src/companion/client.rs`,
  rustdoc in `crates/ratv/src/apple_tv.rs`.
- Tests: `crates/ratv/tests/companion.rs`, `crates/ratv/tests/both.rs`,
  `crates/ratv/tests/logs.rs`,
  `crates/ratv/tests/support/companion_device.rs` (the fake device answers the fetch and the new
  command, and can refuse or hold the fetch), the unit tests in the files above, the fuzz target
  `fuzz/fuzz_targets/companion.rs`, the allocation test `dispatch_allocations`.
- Docs: rustdoc, `README.md`, `crates/ratv/README.md`, `docs/ARCHITECTURE.md` where it names
  the start messages, `CHANGELOG.md`.
- No new ADR. ADR 0045 covers the decision.
- Callers of `ratv`: no code change. On a device that answers the fetch, other message names go
  over the wire.
- Callers of `ratv-companion` that parse events themselves: `Event::parse` now returns
  `Event::MediaControl` for a `MediaControlStatus` event too, so a device that sends both
  events gives two values per change.
