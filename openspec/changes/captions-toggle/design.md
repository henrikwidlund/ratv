# Design

## Context

See proposal.md for the reason. This file says what the captions button of the iPhone remote
sends, what ratv has today, and how the new call `toggle_captions` is built.

### Sources and evidence

The iPhone side comes from a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore,
TVRemoteUI). The device side is known from the names in tvremoted of tvOS 27.3.1
(AppleTV18,1, build 24K330), from two probes on an Apple TV with tvOS 27.3 on 2026-12-24
(`_sv` "715.2"), and from the probe `captions_probe` on the same device on 2026-12-26. The
probes sent their messages with the library as it is, after the connect. No capture of an
iPhone exists.

Each row of the table below has an evidence level:

- `code`: read in the iOS code.
- `capture`: seen in a message log of a real Apple TV.
- `device (tvOS 27.3, 2026-12-24)`: shown by the two probes on a real Apple TV.
- `device (tvOS 27.3, 2026-12-26)`: shown by the probe `captions_probe` on a real Apple TV.
- `assumed`: not read. The row says what is assumed.

### Current State Analysis

Measured against commit `45ced0c`. Short names: `message.rs` is
`crates/ratv-companion/src/message.rs`, `now_playing.rs` is
`crates/ratv-companion/src/now_playing.rs`, `client.rs` is
`crates/ratv/src/companion/client.rs`, `apple_tv.rs` is `crates/ratv/src/apple_tv.rs`,
`error.rs` is `crates/ratv/src/error.rs`, `companion_device.rs` is
`crates/ratv/tests/support/companion_device.rs`.

Counts today: `MediaControl` has 12 commands (`message.rs:393`); 0 of them set a caption
setting. ratv has 0 calls that toggle captions. `AppleTv` has 3 calls for subtitles, all MRP
only: `enable_language` (`apple_tv.rs:1647`), `disable_language` (`apple_tv.rs:1653`) and
`disable_subtitles` (`apple_tv.rs:1693`). The connect reads 1 value from the `_systemInfo`
answer: the Siri setting (`client.rs:1460`).

| # | iPhone | ratv at `45ced0c` | Evidence | This change |
|---|--------|-------------------|----------|-------------|
| 1 | The captions button (button type 16) is a media button. It is not sent as a key (`_hidC`) | no call | code | new call (D1) |
| 2 | The iPhone has six feature bits for a device. Bit 5 is set when the source version of the device is "600.20" or later. A device with no known source version counts as "9999.9", so every bit is set | the `_systemInfo` answer is read only for the Siri setting (`client.rs:1460`, `message.rs:898`); `_sv` of the answer is not read. ratv sends its own `_sv` (`message.rs:211`) | code; that the source version is `_sv` of the `_systemInfo` answer is assumed; how two versions are compared is assumed (D2). `_sv` "715.2" in the `_systemInfo` answer: device (tvOS 27.3, 2026-12-24) | read at connect (D2) |
| 3 | With bit 5: the button flips `captionsEnabled` of the iPhone's own now playing info, and sends the request `ToggleCaptions` with `CaptionsEnabled` as the string "YES" or "NO". When the caption state is not known, the button does nothing | ratv reads `captionsEnabled` of the now playing event into `NowPlaying::captions_enabled` (`now_playing.rs:94`, `now_playing.rs:134`). No `ToggleCaptions` | code; that the string is the state after the flip is assumed. Device (tvOS 27.3, 2026-12-24, two probes): with captions off, "YES" turned them on; with captions on, "NO" turned them off. The device answered after 7 to 16 ms with an empty content. A now playing event with the state named by the string came about 0.6 s after each answer. In the second probe the screen kept the new state for the 15 s after each answer; subtitle lines came and went with the speech while captions were on. Device (tvOS 27.3, 2026-12-26, probe `captions_probe`): the device follows the string. "YES" while captions were on left them on, and "NO" while captions were off left them off; each got an empty answer after 7 ms and no now playing event followed. On the Home Screen with the player app closed, the kept `captions_enabled` was still `Some(false)`; "YES" got an empty answer after 7 ms, the screen did not change and no event followed | sent (D3); no own flip (D7) |
| 4 | Without bit 5: the button sends media control command 13 (set caption setting) with the caption setting 4. The settings are 0 Unknown, 1 Auto, 2 AlwaysOn, 3 ForcedOnly, 4 Toggle. The key of the setting is `MediaCaptionSetting` in a `MediaControlCommand` and `_mcs` in an `_mcc` | commands 1 to 12 (`message.rs:414`); no 13, no `_mcs` (`message.rs:432`), no `MediaCaptionSetting` (`message.rs:458`) | code for the numbers, the keys and the integer type of `MediaCaptionSetting`; the legacy number 13 and the integer type of `_mcs` are assumed. Device (tvOS 27.3, `_sv` "715.2", 2026-12-26): command 13 with the setting 4 got an empty answer after 13 to 15 ms in both forms (`MediaControlCommand` with `MediaCaptionSetting`, and `_mcc` with `_mcs`), and captions stayed off on the screen and in `captions_enabled`. The iPhone does not send command 13 to this device (row 2) | sent (D4) |
| 5 | Without bit 5: at start and after each toggle the iPhone sends command 12 and reads the setting from the answer. With bit 5 it never sends command 12 | `media(MediaControl::GetCaptionSettings)` sends 12 and drops the answer (`client.rs:2698`, `client.rs:2706`); the library never sends 12 by itself | code | not sent (D6) |
| 6 | The iPhone also reads `hasValidCaptionOptions` of the now playing info | not read | code | not read (non-goal) |

Checked on a real Apple TV before the library code (tasks.md, phase 2; tvOS 27.3 only, the
choice of the maintainer on 2026-12-26; no device with an older tvOS is at hand):

- The device follows the string: a string equal to the present state changes nothing (row 3).
- On the Home Screen with nothing playing, `ToggleCaptions` is answered and does nothing. The
  kept `captions_enabled` was not `None` there: the device sent no event that cleared it (row 3).
- Command 13 with the setting 4 did not toggle captions on tvOS 27.3, in either form (row 4).

Device check of the library call (tasks.md, phase 6; Apple TV 4K, AppleTV18,1, tvOS 27.3,
`_sv` "715.2", 2026-12-26, the probe `captions_probe` with the part `lib`). The library chose
the captions request:

- TV app: `toggle_captions` turned captions on. The now playing event with `captionsEnabled`
  true came 0.6 s after the answer, and the screen showed captions at the end of the 15 s.
- HBO Max (`com.wbd.stream`): one call turned captions on and a second call, 48 s later, turned
  them off. Each time the event with the new state came 0.7 s after the call, and the screen
  kept the new state.
- Home Screen, player app closed: `captions_enabled` was still `Some(false)`. The call returned
  `Ok`, the screen did not change and no event followed.
- The call that turns captions off was run in HBO Max only. In the TV app the request with "NO"
  was shown by the probes (row 3).
- No app was found where the toggle does not work. A third app was not tested.

Not known:

- Whether command 13 with the setting 4 toggles captions on a device with a source version
  before "600.20". No device at hand has one.
- Whether a device with an older tvOS answers `ToggleCaptions`, follows the string as tvOS 27.3
  does, and sends a now playing event after it. Row 3 shows this only for tvOS 27.3.

### The fake device

The fake Companion device answers `_systemInfo` without `_sv` (`companion_device.rs:2461`). It
logs each media control command code that is not 5 or 6 (`companion_device.rs:2596`), without
its other keys. Its now playing event has no `captionsEnabled` (`companion_device.rs:1421`). It
does not know `ToggleCaptions`.

## Goals / Non-Goals

**Goals:**

- One call that does what the captions button of the iPhone remote does, with the same messages.
- The call works with a handle that has only Companion.
- Devices with an older tvOS get the older form, as from the iPhone.

**Non-Goals:**

- The non-goals of proposal.md.
- A change to the subtitle calls over MRP, to `subtitle_state` or to the merged now playing
  value.

## Order

This change is number 7 of the changes that make ratv follow the iPhone remote. It is
implemented after the changes 1 to 6 of that series. It builds on two of them:

- `media-control-as-iphone-remote` (number 5). It adds the two media control forms of a
  connection: the status form (`MediaControlCommand`) and the legacy form (`_mcc`). This change
  does not build them. It only adds command 13 and its setting key to both forms (D4).
- `companion-session-as-iphone-remote` (number 1). It changes the connect and the values that
  ratv sends in `_systemInfo`. This change reads one more value from the `_systemInfo` answer
  (D2). It also gives the fake device the error answer of a real device, which the tests of
  this change use.

`media-control-as-iphone-remote` keeps the wire form of `MediaControl` (`_mcc`) and adds the
wrapper `MediaControlCommand(pub MediaControl)` for the status form. It has no fallback per
command, and it sets the form one time at connect. This change follows all three. In the legacy
form the first media control flags can come after `connect` returns. Nothing here reads the
media control flags: the choice of D2 reads only the `_systemInfo` answer, and command 13 is
sent without a check of the flags.

Requirements of the living specs that an earlier change also modifies. The deltas of this
change are written against the living specs at commit `45ced0c`, plus only the captions part
(task 1.1 checked them):

| Capability | Requirement | Also modified by | Part of this change |
|------------|-------------|------------------|---------------------|
| `apple-tv-handle` | Some calls use Companion only | `touch-as-iphone-remote` (number 3, adds `swipe_direction`) and `text-input-as-iphone-remote` (number 4, adds `text_field` and `delete_text`) | `toggle_captions` in the list of calls |
| `error-model` | is_not_sent tells that a request was not sent | none expected | `CaptionsUnknown` in the list |

All other requirements of this change are `ADDED`.

The requirement "Companion media control" of `playback-control` lists the command codes. Change
5 modifies it. This change does not modify it: command 13 is its own `ADDED` requirement.

## Decisions

### D1. One call: `toggle_captions`

`companion::Client::toggle_captions` and `AppleTv::toggle_captions` take no argument and return
`Result<(), Error>`. The name follows Apple's button name (CaptionsToggle) and the request name.

`AppleTv::toggle_captions` uses Companion only, through `need_companion` (`apple_tv.rs:742`),
as `launch_app` does (`apple_tv.rs:1820`): a
handle without a Companion client fails with `Error::NotConnected(Protocol::Companion)`. There
is no fallback to MRP: MRP has no toggle command, and the iPhone sends this button over
Companion.

Alternative: `set_captions(bool)`. Rejected: the older form can only toggle, so the call could
not keep its promise on older devices.

### D2. The form is chosen at connect from the source version

The connect already waits for the `_systemInfo` answer and fails without it (`client.rs:1459`).
It reads the Siri setting from that answer (`client.rs:1460`). In the same place it reads `_sv`
from the content of the answer and keeps one flag for the connection: "has the captions
request".

- `_sv` is "600.20" or later: the captions request (D3).
- `_sv` is missing, is not a string, or cannot be read as a version: the captions request. The
  iPhone counts an unknown source version as "9999.9". That a value that cannot be read counts
  as unknown is assumed; the code read shows only the case of no known source version.
- Else: the caption setting command (D4).

Compare rule: the value is split at each `.`. Each part is read as a number without a sign: a
part holds only the digits 0 to 9, so a part with `+` or `-` cannot be read.
Parts are compared from the left as numbers. A missing part counts as 0. So "600.3" is before
"600.20", and "601" is after it. A value with a part that is not a number, with an empty part,
or with a part that does not fit in 32 bits cannot be read. This holds for every part: the
whole value is checked before the compare, so "550.x" cannot be read and gives the captions
request, though its first part is before 600. The rule of the iPhone was not read; this rule is
assumed. For every value of the form "number.number" it gives the result of a compare of
version strings by their numbers.

The flag does not change while the connection is open. A new connection reads it again
(ADR 0010).

The reader is a public function of `ratv-companion` (sans-IO, ADR 0002) and is called from the
fuzz target `companion` (ADR 0006).

Alternative: send `ToggleCaptions` first and send command 13 when the device answers with an
error. Rejected: the iPhone does not do this, and a device with captions that cannot change
could answer with an error too.

### D3. The captions request (`ToggleCaptions`)

The call reads `captions_enabled` of the Companion now playing value of the client
(`Client::now_playing`):

- `Some(false)`: it sends the request `ToggleCaptions` with the content
  `{ "CaptionsEnabled": "YES" }`.
- `Some(true)`: the same with "NO".
- `None`: it fails with the new `Error::CaptionsUnknown` and sends nothing. The iPhone ignores
  the button in this case. A call that returns `Ok` and does nothing is hard to use, so the
  library returns a typed error (ADR 0015). On the wire both do the same: nothing is sent.

The call waits for the answer, as every Companion request (`client.rs:1909`). The answer has no
content that is read.

The call does not change the now playing value. `captions_enabled` changes when the device
sends a now playing event with the new state (`client.rs:3635`). On tvOS 27.3 an event with the
state named by the string came about 0.6 s after the answer (row 3). See D7.

`AppleTv::toggle_captions` passes the call on. It does not read the merged now playing value:
the iPhone reads the Companion value, and the merged value takes `captions_enabled` from
Companion only for the same title.

### D4. The caption setting command (command 13)

`MediaControl` gets the variant `SetCaptionSettings(CaptionSetting)` with the code 13.
`CaptionSetting` has the five values of row 4. The setting is written as an integer with the key
`_mcs` by `MediaControl` (the legacy form) and with the key `MediaCaptionSetting` by the wrapper
`MediaControlCommand` (the status form).

`toggle_captions` sends `MediaControl::SetCaptionSettings(CaptionSetting::Toggle)` through
`media` (`client.rs:2706`), so it uses the media control form of the connection. It does not
read the caption state first: the device toggles. The answer is dropped, as for the other
commands.

The maintainer decided on 2026-12-26 that this form is shipped as the iPhone sends it, though
no device at hand shows that it toggles: tvOS 27.3 answered command 13 and did nothing (row 4),
and the iPhone does not send command 13 to that device. The README names the form under "Not
tested".

Only `Toggle` is sent by the library itself. The other values are
sent as given by a caller of `media`; the rustdoc says that they were not tested.

Alternative: a variant `ToggleCaptions` without a value. Rejected: it has the same name as the
request of D3 and hides the command that is on the wire.

### D5. Results and edge cases

Each rule follows the nearest call of today.

| Case | Result | Follows |
|------|--------|---------|
| No argument | nothing to check | |
| Connection closed | `Error::Closed` at once, before the caption state is read, nothing sent | `turn_on` (`client.rs:3256`) |
| Handle without Companion | `Error::NotConnected(Protocol::Companion)`, nothing sent | `need_companion` (`apple_tv.rs:742`) |
| Handle whose Companion client has closed | `Error::Closed`, also when MRP is open | `launch_app` |
| Caption state not known (captions request only) | `Error::CaptionsUnknown`, nothing sent | D3 |
| Outbox full | `Error::QueueFull`, nothing sent | `request`, in `queue` (`client.rs:2258`) |
| Not written within the timeout | `Error::SendTimeout`, removed from the outbox. No new test: the call adds no code on this path | `request`, in `send_request` (`client.rs:1925`), and its tests |
| Device does not answer | `Error::NoAnswer` after `ClientOptions::timeout`; counts as a silent timeout | `request`, in `send_request` (`client.rs:1925`) |
| Device answers with an error | that error; the other form is not sent | `media` |
| Two calls at once | each call reads the state and sends its own request; no lock, no order. Before a now playing event with the new state both send the same value | `media` |
| Returned future dropped | the request may still be sent. No new test: the call adds no code on this path | `request` and its tests |

### D6. Command 12 is not sent to an older device

The iPhone sends command 12 at start and after each toggle, and reads the caption setting from
the answer to draw its button (row 5). The maintainer decided on 2026-12-24 that ratv does not
send it. This is a kept difference from the iPhone remote (ADR 0045).

Reason: the library has no public value for the caption setting, so the answer would be
dropped. The toggle itself needs no state on an older device. A caller that wants the message
can send `media(MediaControl::GetCaptionSettings)`.

Alternative: send command 12 at connect and after each toggle, read `MediaCaptionSetting` or
`_mcs` from the answer, and add a public value for it. Rejected by the maintainer.

### D7. The kept caption state is not flipped by the call

The iPhone flips its own copy of `captionsEnabled` before it sends `ToggleCaptions` (row 3). The
maintainer decided on 2026-12-24 that ratv does not: `captions_enabled` holds only what the
device sent. This is a kept difference from the iPhone remote (ADR 0045).

Reason: the now playing value reports what the device sent (ADR 0024). The background task owns
the sender of the value (`client.rs:1383`); a call that also writes it needs new shared state.
On tvOS 27.3 the device sent a now playing event with the state named by the string about 0.6 s
after each answer (row 3).

No device with an older tvOS is at hand, so task 2.3 did not run and the event is shown only
for tvOS 27.3. The maintainer decided on 2026-12-24 what happens if a device is found to send
none: the artifacts are updated, and the maintainer decides with the data of the probe.

## Public API

`ratv`:

```rust
impl companion::Client {
    /// Turns the captions of the playing item on or off, as the captions
    /// button of the iPhone remote does.
    pub async fn toggle_captions(&self) -> Result<(), Error>;
}

impl AppleTv {
    /// Needs Companion.
    pub async fn toggle_captions(&self) -> Result<(), Error>;
}

#[non_exhaustive]
pub enum Error {
    // ...
    /// The device did not say whether captions are on. Nothing was sent.
    CaptionsUnknown,
}
```

`ratv-companion` (`message`). `ratv::companion` re-exports `CaptionSetting`, as it does
`MediaControl`:

```rust
/// Request `ToggleCaptions`. `enabled` is the wanted state.
pub struct ToggleCaptions {
    pub enabled: bool,
}

/// Caption setting of media control command 13.
pub enum CaptionSetting {
    Unknown = 0,
    Auto = 1,
    AlwaysOn = 2,
    ForcedOnly = 3,
    Toggle = 4,
}

pub enum MediaControl {
    // ...
    SetCaptionSettings(CaptionSetting), // new, code 13
}

/// True if the device of this `_systemInfo` answer has the request
/// `ToggleCaptions`: no source version, one that cannot be read, or
/// "600.20" or later.
pub fn has_toggle_captions(msg: &Message<'_>) -> bool;
```

Usage:

```rust
match tv.toggle_captions().await {
    Ok(()) => {}
    // The device reported no caption state on this connection.
    Err(ratv::Error::CaptionsUnknown) => {}
    Err(err) => return Err(err),
}
```

Breaking: `MediaControl` is not `#[non_exhaustive]`, so the new variant breaks code that matches
every variant. This holds for `ratv-companion` and for the re-export in `ratv::companion`.
`Error` is `#[non_exhaustive]`; the new variant does not break callers. The new calls break
nothing.

## Bounds

- No new queue, buffer or task. `toggle_captions` sends one request through the outbox of the
  connection, with its size limit, and waits at most `ClientOptions::timeout` for the answer.
- The `_sv` value is read from a message that is already inside the frame size limit. The
  reader makes no copy and keeps no text: the connection keeps one flag. A part that does not
  fit in 32 bits makes the value "cannot be read" (D2).
- `ToggleCaptions` has a fixed size.

## Hot paths

None is touched. The source version is read one time at connect, without an allocation. The
read of a now playing event does not change, so `dispatch_allocations` does not change. A
`toggle_captions` call allocates what any request allocates; it is a user action, not a hot
path.

## Risks / Trade-offs

Failure modes (public API, a new reader of device data, a new request):

- [A device with an older tvOS than 27.3 does not know `ToggleCaptions`, or answers and does
  nothing] → Not tested: no device with an older tvOS is at hand (task 2.3 did not run). The
  risk stays open. The README names tvOS 27.3 as the only version tested.
- ["YES" means the present state, not the wanted one] → On tvOS 27.3 the device showed the
  wanted state: "YES" turned captions on and "NO" turned them off (row 3). Not tested on an
  older tvOS. The string is in one place of the message type.
- [A device with an older tvOS than 27.3 sends no now playing event after a toggle, so the next
  call sends the same value] → Not tested: no device with an older tvOS is at hand. If a device
  is found to send none, the maintainer decides with the data (D7).
- [The iPhone compares two source versions in another way, or does not count a value that
  cannot be read as unknown] → Assumed (D2). The results differ only for values that are not
  of the form "number.number". A device test cannot show the rule of the iPhone; only a read of
  the iOS code can. A wrong form gives a device error or no effect, and the reader never fails
  or panics.
- [`_sv` of the `_systemInfo` answer is not the value that the iPhone compares] → Assumed. A
  wrong form gives a device error that the caller sees, or no effect. The device check of the
  last phase names the `_sv` and the form of each test device.
- [No device at hand has a source version before "600.20"] → The probe sends command 13 to the
  device at hand anyway. No device showed that command 13 toggles. The maintainer decided on
  2026-12-26 to ship the older form as the iPhone sends it, named as not tested (D4).
- [A device sends an `_sv` that is long, empty or not a version] → The reader does not fail and
  does not panic; such a value gives the captions request. The fuzz target calls the reader.
- [`captions_enabled` is old: a partial now playing event keeps the last value] → The call sends
  the opposite of the kept value, as the iPhone does with its copy. The device decides what
  happens; a later now playing event corrects the value.
- [Nothing plays] → `captions_enabled` is `None` when the device reported no value for it: the
  call fails with `Error::CaptionsUnknown`. On an older device command 13 is sent; the device
  decides.
- [A caller matches every variant of `MediaControl`] → Named as breaking in proposal.md and
  `CHANGELOG.md`.
- [A caller expects `toggle_captions` and `disable_subtitles` to agree] → They use different
  protocols and may differ per app. The rustdoc of both names the other call.

Trade-off: the library does not know the caption state of an older device (D6), so a caller
cannot show it there.

## Migration Plan

No migration for callers of `ratv`, except code that matches every variant of
`companion::MediaControl`: add an arm for `SetCaptionSettings`.

Verification target:

- Unit tests in `message.rs`: the content of `ToggleCaptions` for both states, the code and the
  setting key of command 13 in both forms, each `CaptionSetting` number, and the source version
  reader with the values of D2.
- Tests against the fake device in `crates/ratv/tests/companion.rs` and
  `crates/ratv/tests/both.rs`: each scenario of the spec deltas, except the scenarios of "The
  source version is compared part by part" and "Caption messages of the protocol crate", which
  are unit tests of `ratv-companion`; and each row of D5, except the two rows that follow
  `request` without new code (`Error::SendTimeout` and the dropped future).
- The fuzz target `companion` calls `has_toggle_captions`.
- A test with a real Apple TV, before the library code (phase 2) and as the last task (phase 6).
- Feature sets: every set of the project context. The new calls exist with `companion`.

Rollback: the change adds calls and one enum variant. Reverting the commit removes them.

## Open Questions

None. The maintainer decided the two kept differences on 2026-12-24 (D6 and D7).
