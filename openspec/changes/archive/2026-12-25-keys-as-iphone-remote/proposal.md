# Proposal

## Why

ratv does not send keys over Companion as the iPhone remote does. A code read of iOS 27.3.1 and
tvOS 27.3.1 on 2026-12-24 found these differences:

- A bug: ratv names the key codes 15, 16, 18 and 19 in another way than Apple. `Key::PageUp`
  sends the Mute key, `Key::PageDown` sends the Power key, and `Key::ChannelUp` and
  `Key::ChannelDown` send the codes that Apple names Page Up and Page Down.
- `control_center` sends code 19, the Power key. The iPhone remote holds the Home key for 2.0 s.
  ratv keeps code 19 (What Changes, item 2).
- `press` waits for the answer to the key down event before it sends the key up event. The
  iPhone remote sends both with no wait.
- The iPhone remote also sends a key as one message (`_hBtS` 0). ratv has this form only for
  the Siri key.

The Apple TV is built and tested against the iPhone remote. The maintainer decided on
2026-12-24 that the Companion connection follows the iPhone remote in every part
([ADR 0045](../../../docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md)).
This change does it for the keys.

## What Changes

1. **Key codes 15 to 19.**
   - **BREAKING**: `HidCommand` and `Key` use Apple's meaning: 15 is `PageUp`, 16 is `PageDown`,
     18 is `Mute`, 19 is `Power`. `Key::PageUp` and
     `Key::PageDown` still compile and send another code than at commit `3be1bcb`.
   - **BREAKING**: `Key::ChannelUp`, `Key::ChannelDown`, `HidCommand::ChannelIncrement` and
     `HidCommand::ChannelDecrement` are removed. The channel buttons of the iPhone remote send
     the codes 15 and 16, which are `PageUp` and `PageDown`.
   - New `Key::Mute` (18) and `Key::Power` (19). `Key::Power` is Companion only. On tvOS 27.3 a
     press opened Control Center, a hold of 2 s put the device to sleep, and a press while asleep
     woke it. A wake by this key is not seen in the power state that ratv reports. `turn_on` and
     `turn_off` do not change: they send `Wake` (13) and `Sleep` (12), and they are the calls that
     track the power state.
   - `Key::Mute` also maps to the MRP button `Mute`, but only when a test with a real Apple TV
     shows that this MRP button works. The test runs before the mapping is coded (tasks.md,
     phase 2). When the test fails, `Key::Mute` is Companion only.
   - A key that shows no effect on the test device stays, with a note in
     `crates/ratv/README.md`.
2. **Control Center.** `control_center` presses `Key::Power` (code 19, down, then up), as at commit
   `3be1bcb`, where it presses `Key::PageDown`, which sends code 19. On tvOS 27.3 this opened
   Control Center. It needs Companion: with only MRP it fails with
   `Error::NotConnected(Protocol::Companion)`. The iPhone remote holds the Home key for 2.0 s; ratv
   keeps code 19, a named difference (design.md D3).
3. **Key timing.** A Companion `press` queues the key down event and the key up event together
   and does not wait for the answer to the first before it sends the second. Both answers are
   still read, and an error of either is returned.
4. **Click.** New `companion::Client::click`: one `_hidC` request with `_hBtS` 0. The device
   makes key down and key up from it. New `AppleTv::click(key)`: it uses Companion, else it
   sends a `press` over MRP, as `press` picks its protocol. A key without a Companion code
   (`Key::TopMenu`) goes over MRP, and without MRP the call fails with the error that `press`
   gives.

Not in this change:

- `tap`, the touch phases and swipes. They are the next change (`touch-as-iphone-remote`),
  which uses the key calls of this change.
- The start, the envelope and the close of the connection (`companion-session-as-iphone-remote`,
  the change before this one).
- `hold`, `key_down`, `key`, `double_tap`, `app_switcher`, `context_menu`, `turn_on` and
  `turn_off`: they keep their form. A held button of the iPhone remote sends key down at finger
  down and key up at finger up, which is what `hold` and `key_down` send.
- MRP: no message changes. The MRP button `Mute` exists today (`ratv_mrp::hid::Button::Mute`).
- The names of the feature flag path of iOS (`HIDCommand`, `HIDButtonState`). Release iOS
  27.3.1 uses `_hidC`.

Protocol messages: Companion `_hidC` with `_hBtS` 0, 1 and 2, and `_siriStop` (a Menu click
ends a held Siri session). MRP `SendButtonEventMessage` (the button `Mute`, and the buttons of `click`).

Source: a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteUI, TVRemoteCore, Rapport)
and tvOS 27.3.1 (AppleTV18,1, build 24K330: rapportd). No capture of an iPhone exists. A probe
on a real Apple TV with tvOS 27.3 on 2026-12-24 sent the codes 15 to 19 and one click as raw
`_hidC` messages; design.md D1 has the results. The change must be tested on a real Apple TV
with tvOS 27.3 or later, and `control_center`, `press` and `click` also on the oldest tvOS of a
test device (ADR 0045).

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `keys-and-touch`: the meaning of the key codes 15, 16, 18 and 19; `Mute` and `Power`;
  no channel keys; `control_center` as a press of code 19; `press` without a wait between down and up,
  its time limit and the order of its results; `click`.
- `apple-tv-handle`: `click` uses Companion, else MRP; `control_center` needs Companion.
- `device-services`: a click of `Sleep` or `Wake` sets or clears the sleep start, as a press.
- `siri-voice-input`: a click of Menu ends a held Companion Siri session.

## Impact

- Code: `crates/ratv-companion/src/message.rs` (`HidCommand`),
  `crates/ratv/src/apple_tv.rs` (`Key`, `control_center`, `click`),
  `crates/ratv/src/companion/client.rs` (`press`, `click`).
- Tests: the unit tests in the files above, `crates/ratv/tests/companion.rs`,
  `crates/ratv/tests/both.rs`, `crates/ratv/tests/mrp.rs`,
  `crates/ratv/tests/support/companion_device.rs` (the fake device can hold, refuse or not
  answer one key event), a new allocation test for `press`.
- No parser changes, so no fuzz target changes.
- Examples: `crates/ratv/examples/remote.rs` uses the removed names and `Key::PageDown` for
  Control Center. A probe example for the device tests.
- Docs: rustdoc, `crates/ratv/README.md` (`README.md` is a link to it), `CHANGELOG.md`.
- ADRs: this change follows ADR 0045. It keeps keys that may show no effect on the test device;
  adr.md says what that means for ADR 0019.
- Callers: code that uses `Key::ChannelUp`, `Key::ChannelDown`, `HidCommand::ChannelIncrement`
  or `HidCommand::ChannelDecrement` does not compile. Code that uses `Key::PageUp`,
  `Key::PageDown`, `HidCommand::PageUp` or `HidCommand::PageDown` compiles and sends another key
  code: the code that Apple names so. A caller that pressed `Key::PageDown` to open Control
  Center calls `control_center`.
