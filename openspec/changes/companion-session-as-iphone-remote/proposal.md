# Proposal

## Why

The start and the close of a Companion connection differ from what the iPhone remote sends. A
code read of iOS 27.3.1 and tvOS 27.3.1 on 2026-12-24 found these differences: the order of the
start messages, the form of the event registrations, the fields of a request, the values of
`_systemInfo` and `_sessionStart`, the answer to a request of the device, and the messages of a
close.

The Apple TV is built and tested against the iPhone remote. A message or an order that only ratv
uses can stop working with any tvOS update. The maintainer decided on 2026-12-24 to match the
iPhone remote in every part of the Companion connection
([ADR 0045](../../../docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md)). The
work is done part by part. This change is the first part: the session, which is the start, the
message envelope and the close. The other parts build on it.

## What Changes

Companion only. MRP does not change.

1. **Start order.** The connect queues its start messages in the order of the iPhone remote:
   `_systemInfo`, `_sessionStart`, `TVRCSessionStart`, and then each event registration next to
   its fetch. `FetchAttentionState` is sent before the `TVSystemStatus` registration.
   `_touchStart` and `_tiStart` are sent when `TVRCSessionStart` is answered.
2. **Event registrations.** Each registration is its own `_interest` event with one name. The
   connect registers `_iMC`, `SiriStatus`, `TVSystemStatus`, `SystemStatus`, `SupportedActions`
   and `NowPlayingInfo`.
   - `SiriStatus` is new.
   - `_siriEndpoint` is not registered: the iPhone remote does not register it. The library still
     answers the request and sends `Event::SiriEndpoint` when the device sends it. If the device
     test shows that the request does not come without the registration, the registration still
     stays out, and the docs of `Siri::finish` change.
   - `SystemStatus` and `_iMC` stay, though the iPhone remote does not register them at connect:
     the maintainer keeps the messages that only ratv sends.
3. **Envelope.** Each request has `_btHP` false. The transaction id is a 32-bit counter that
   starts at a random value and skips 0.
4. **`_systemInfo`.** `_sv` is "715.2", `_idsID` is text, and the new key `_clSrv` names the
   service.
5. **`_sessionStart`.** `_sid` comes from a counter of the process, and the content has `_btHP`.
   A device that refuses a new form of items 3 to 5 is found by the device test; the library
   has no fallback at run time for these forms.
6. **Requests of the device.** A request that the library does not know gets the error answer of
   a request without a handler (`_ec` 58822, `_ed` "RPErrorDomain", `_rT` 0, empty content), as
   `_siriEndpoint` gets today. Such an answer is dropped when the outbox is full; the answer to
   `_siriEndpoint` still skips the outbox limit.
7. **Close.** `close` and the drop of the last clone send `TVRCSessionStop`, one `_interest`
   event per registration that the iPhone remote removes, `_tiStop`, `_touchStop` with the id of
   the `_touchStart` answer, and then `_sessionStop` with `_sid` and `_btHP` and without `_srvT`.
   The time limits of the close do not change.
8. **Fake Companion device.** It answers a request without a handler in the form of a real
   device, and it sends no `_i` in a response.
9. **Siri spec fix.** The requirement "Dropping a Siri releases it" names the Menu case: a Menu
   key down that comes before the `Siri` read that `_siriStart` was not sent still sends its
   `_siriStop`. The requirement "A Menu key ends the Companion Siri session" names the other
   side: after that read, a Menu key sends no `_siriStop`. The code does not change; the
   rustdoc already says so.

- **BREAKING** (`ratv-companion` only): `SiriEndpointReply` is renamed to `NoHandlerReply`;
  `TouchStop` gets the field `id`.

Non-goals:

- The Siri Remote and Top Shelf messages that the iPhone remote sends at connect
  (`FetchSiriRemoteInfo`, `PushSiriRemoteInfo`, `FetchCurrentTopShelfItemsEvent`,
  `TopShelfItems`). They belong to features that the library does not have (ADR 0018). The
  maintainer decided not to send them.
- The media control messages (`MediaControlStatus`, `FetchMediaControlStatus`,
  `MediaControlCommand`). The connect keeps the `_iMC` registration, in the place where the
  iPhone remote registers its media control event.
- Keys, touch events, text input and apps. The text calls still start the text session again
  for each call.
- The values of `_systemInfo` that the code read does not show (`_bf`, `_cf`, `_clFl`, `_sf`, and
  the keys that ratv does not send, except `_clSrv`). They stay as they are.
- All MRP differences.

Protocol messages: Companion `_systemInfo`, `_sessionStart`, `_sessionStop`, `TVRCSessionStart`,
`TVRCSessionStop`, `_interest`, `_touchStart`, `_touchStop`, `_tiStart`, `_tiStop`,
`FetchAttentionState`, `FetchSiriStatus`, `FetchSupportedActionsEvent`,
`FetchCurrentNowPlayingInfoEvent`, `_siriEndpoint` and `_siriStop`, and the events `_iMC`,
`SiriStatus`, `TVSystemStatus`, `SystemStatus`, `SupportedActions` and `NowPlayingInfo`.

Source: a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore, Rapport) and
tvOS 27.3.1 (AppleTV18,1, build 24K330: rapportd, tvremoted). No capture of an iPhone exists.
A probe on a real Apple TV with tvOS 27.3 (2026-12-24) checked some answers of the device: the
touch id, the answers to the close requests and to an unknown request, and one `_interest` event
per name.
The change must be tested on a real Apple TV with tvOS 27.3 or later, and on the oldest tvOS
version that is available (the library is also used with tvOS 26).

No new dependencies.

## Capabilities

### New Capabilities

### Modified Capabilities

- `companion-connection`: the order of the start messages; one `_interest` event per event name
  and the registered events; `_btHP` on requests; the transaction id; the `_systemInfo` and
  `_sessionStart` fields; the answer to a request of the device that the library does not know,
  and what happens to it when the outbox is full; the close messages and their order.
- `connection-lifecycle`: all close messages skip the outbox limit; the drop of the last clone
  and a connect that fails after the session started send them too.
- `siri-voice-input`: "Dropping a Siri releases it" and "A Menu key ends the Companion Siri
  session" name the Menu case, as the code behaves.

## Impact

- Code: `crates/ratv-companion/src/message.rs`, `crates/ratv/src/companion/client.rs`.
- Tests: `crates/ratv/tests/companion.rs`, `crates/ratv/tests/both.rs`,
  `crates/ratv/tests/logs.rs`, `crates/ratv/tests/support/companion_device.rs` (the fake device
  follows the new sequence and answers a request without a handler in the form of a real
  device), the unit tests in the two code files, `fuzz/fuzz_targets/companion.rs`.
- Docs: rustdoc, `docs/ARCHITECTURE.md`, `CHANGELOG.md`; `README.md` and `crates/ratv/README.md`
  only if the device test shows that `_siriEndpoint` does not come without its registration.
- ADR 0045 (new).
- Callers of `ratv`: no signature changes. A connect and a close send more messages. If the
  device does not send `_siriEndpoint` without its registration, `Event::SiriEndpoint` is not
  sent anymore.
- Callers of `ratv-companion`: code that uses `SiriEndpointReply` or builds `TouchStop` does not
  compile.
