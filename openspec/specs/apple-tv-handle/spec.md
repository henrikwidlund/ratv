# apple-tv-handle Specification

## Purpose

Gives a caller one handle for an Apple TV that connects Companion and MRP, picks the protocol for
each call, reports the state of each protocol, and adds a missing protocol later. The handle
exists only when the features `companion` and `mrp` are both on; see
`build-features-and-platforms`.

## Requirements

### Requirement: Connect opens both protocols in parallel and keeps what connects
`AppleTv::connect` SHALL connect Companion and MRP at the same time, each only if its endpoint is
given, and return when both have connected or failed. It SHALL succeed when at least one protocol
connects. When none connects, it SHALL fail with the Companion error, else with the MRP error.
On success, `connect_error` SHALL give the error of the protocol that did not connect.

#### Scenario: Companion is refused and MRP connects
- **WHEN** the Companion port refuses the connection and MRP connects
- **THEN** `connect` returns a handle with MRP open and Companion not open
- **AND** `connect_error(Protocol::Companion)` returns the refused error

#### Scenario: Both protocols fail
- **WHEN** both endpoints refuse the connection
- **THEN** `connect` fails with the Companion error, an `Error::Io`

### Requirement: A dropped connect future closes what it opened
When the `AppleTv::connect` future is dropped before it ends, each protocol that is still
connecting SHALL close as `connection-lifecycle` says for a dropped connect future. A protocol that
has connected SHALL close as `connection-lifecycle` says for a dropped client.

#### Scenario: Connect future dropped
- **WHEN** the caller drops the `AppleTv::connect` future after Companion connected and while MRP is still connecting
- **THEN** MRP closes as for a dropped connect future and Companion closes as for a dropped client

### Requirement: Endpoints name the address of each protocol
`Endpoints` SHALL hold the Companion address (`_companion-link._tcp`) and the AirPlay address
(`_airplay._tcp`), which MRP uses. `Endpoints::new` SHALL take the Companion address first.
`Endpoints` SHALL be `#[non_exhaustive]`, so code outside the crate builds it with `new` or from
`Endpoints::default()` and its public fields, not with a struct literal.

#### Scenario: Endpoints with MRP only
- **WHEN** a caller calls `Endpoints::new(None, Some(addr))`
- **THEN** `companion` is `None` and `airplay` is `Some(addr)`

### Requirement: A handle needs at least one endpoint
`AppleTv::connect` SHALL fail with `Error::NoEndpoints` when no endpoint is given.
`AppleTv::from_clients` SHALL fail with `Error::NoEndpoints` when both clients are `None`.

#### Scenario: Default endpoints
- **WHEN** a caller calls `AppleTv::connect` with `Endpoints::default()`
- **THEN** the call fails with `Error::NoEndpoints` and nothing is connected

### Requirement: Option checks come before any connect
`AppleTv::connect` and `AppleTv::connect_missing` SHALL check the options before they open a
connection, with the checks and errors of a client connect in `connection-lifecycle`.
`connect_missing` SHALL do this check also when all protocols are open.

#### Scenario: Zero timeout with all protocols open
- **WHEN** both protocols are open and `connect_missing` is called with `ClientOptions::timeout` set to zero
- **THEN** the call fails with `Error::InvalidArgument(Argument::Timeout)` and does not return `Ok(None)`

### Requirement: A handle is made from clients that connected on their own
`AppleTv::from_clients` SHALL make a handle from a Companion client, an MRP client, or both,
connected on their own. A caller should pass clients of the same device. It SHALL use those of
the given options that `playback-control` names. `connect_error` SHALL be `None` for
both protocols. A client that has closed SHALL be kept, as in a handle where that protocol
closed.

#### Scenario: Handle from an MRP client
- **WHEN** a caller passes `None` for Companion and a connected MRP client
- **THEN** the handle uses that MRP client for calls that MRP supports
- **AND** `connect_error` returns `None` for both protocols

### Requirement: from_clients with Companion needs a Tokio runtime
With a Companion client, `AppleTv::from_clients` SHALL start a task that merges now playing, so
it panics outside a Tokio runtime. A caller should call it inside a Tokio runtime.

#### Scenario: Companion client outside a Tokio runtime
- **WHEN** a caller calls `from_clients` with a Companion client outside a Tokio runtime
- **THEN** the call panics

### Requirement: connect_missing returns a new handle with the missing protocols
`AppleTv::connect_missing` SHALL connect only the protocols that are not open and return a new
handle with them and the open protocols of the old handle. The open protocols SHALL stay
connected, and the old handle SHALL NOT get the new protocols. It SHALL return `None` when all
protocols are open. The new handle SHALL keep the options of the old one that
`playback-control` names.

#### Scenario: MRP closed and connects again
- **WHEN** MRP of a handle has closed, Companion is open, and `connect_missing` is called
- **THEN** a new handle is returned with the open Companion client and a new MRP client
- **AND** the old handle still has the closed MRP client

#### Scenario: All protocols open
- **WHEN** both protocols are open and `connect_missing` is called with valid options
- **THEN** it returns `Ok(None)` and connects nothing

### Requirement: The new handle replaces the old one
The old handle shares the open protocols with the new one, so a caller should replace it and
should not call `close` on it. Receivers of `now_playing` and `volume` from the old handle SHALL
NOT get data from the added protocols; a caller should get them again from the new handle. When
the `connect_missing` future is dropped before it ends, a protocol that is still connecting SHALL
close as in `connect`, and the open protocols of the old handle SHALL stay open.

#### Scenario: Old receiver after an added MRP
- **WHEN** MRP of the handle has closed, `connect_missing` connects MRP again, and the caller keeps the `volume` receiver of the old handle
- **THEN** that receiver gets no data from the new MRP connection

### Requirement: A closed protocol that does not connect again is left out
A protocol that has closed and does not connect again in `AppleTv::connect_missing` SHALL NOT be
in the new handle. There, `companion()` or `mrp()` SHALL give `None` for it, and calls that need
it SHALL fail with `Error::NotConnected`.

#### Scenario: Closed protocol does not connect again
- **WHEN** both protocols of a handle have closed, and `connect_missing` connects Companion again but not MRP
- **THEN** `mrp()` of the new handle returns `None`
- **AND** `seek(10.0)` on the new handle fails with `Error::NotConnected(Protocol::Mrp)`

### Requirement: connect_missing adds a protocol that never connected
`AppleTv::connect_missing` SHALL also connect a protocol that did not connect in `connect`.
When no missing protocol connects, it SHALL fail with the Companion error, else the MRP error,
and with `Error::NoEndpoints` when no missing protocol has an endpoint. On failure the old handle
SHALL keep its protocols, so `closed` still returns at once for a protocol that closed, and a
caller should wait before the next try. A protocol that never connected SHALL give no event of
`closed`.

#### Scenario: Missing protocol has no endpoint
- **WHEN** Companion did not connect and `connect_missing` gets endpoints without a Companion address
- **THEN** it fails with `Error::NoEndpoints` and MRP stays connected

#### Scenario: Missing protocol is still refused
- **WHEN** Companion is still refused on `connect_missing`
- **THEN** it fails with the refused error and MRP stays connected

### Requirement: The state of each protocol can be read
`AppleTv::is_open(protocol)` SHALL be true only while that protocol is connected and has not
closed. `AppleTv::is_connected` SHALL be true until one of the connected protocols closes.
`AppleTv::connect_error(protocol)` SHALL give why that protocol did not connect in `connect` or
`connect_missing`, and `None` if it connected or had no endpoint. After `connect_missing`, it
SHALL give the errors of the protocols that are still missing.

#### Scenario: One protocol closes
- **WHEN** MRP closes while Companion stays open
- **THEN** `is_open(Protocol::Mrp)` is false, `is_open(Protocol::Companion)` is true and `is_connected` is false

### Requirement: The protocol clients stay reachable
`AppleTv::companion()` and `AppleTv::mrp()` SHALL return the client of that protocol if it
connected, also after it closed, and `None` if this handle has no client of it. Calls that
only one client has, such as Companion events and changes to the output devices, SHALL be
reached through them.

#### Scenario: Closed client is still returned
- **WHEN** MRP connected and then closed
- **THEN** `mrp()` returns the MRP client, and its `is_connected` is false

### Requirement: Clones of a handle share the connections
Clones of `AppleTv` SHALL share the connections. When the last clone is dropped, each client
SHALL close as `connection-lifecycle` describes for a dropped client. Clones of the clients from
`companion()` and `mrp()` and handles from `connect_missing` SHALL keep the connection of their
protocol open too; the guards that do the same are in `keys-and-touch` and `siri-voice-input`. A
caller should call `close` to wait for the close.

#### Scenario: A clone keeps the connections
- **WHEN** a caller clones a handle and drops the first one
- **THEN** the clone still works and both connections stay open

### Requirement: Each call uses a fixed protocol, or A else B
Each `AppleTv` call SHALL use one fixed protocol, or a fixed pair "A, else B", unless
`playback-control` says otherwise. "A, else B" SHALL mean: A when it is open, B when A is not
open but B is. When both are open or both are closed, A SHALL be used, and a closed client SHALL
fail with `Error::Closed`.

#### Scenario: A has closed
- **WHEN** A of an "A, else B" call has closed, B is open, and the call is made
- **THEN** the call goes over B

#### Scenario: Both protocols closed
- **WHEN** both protocols of an "A, else B" call have closed and the call is made
- **THEN** the call uses A and fails with `Error::Closed`

### Requirement: Keys use Companion, else MRP
`press`, `click`, `double_tap`, `hold`, `key_down`, `key`, `app_switcher` and `context_menu`
SHALL use Companion, else MRP. A key that one protocol lacks SHALL use the other;
the keys of each protocol are in `keys-and-touch`. `control_center` presses `Key::Power`, which
has no MRP button, so it SHALL need Companion. What `click` sends over MRP is in
`keys-and-touch`.

#### Scenario: Key with both protocols open
- **WHEN** both protocols are open and `press(Key::Select)` is called
- **THEN** the press goes over Companion

#### Scenario: A Companion-only key without Companion
- **WHEN** a handle with only MRP calls `press(Key::Guide)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: An MRP-only key without MRP
- **WHEN** a handle with only Companion calls `press(Key::TopMenu)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Mrp)` and nothing is sent

#### Scenario: Control Center without Companion
- **WHEN** a handle with only MRP calls `control_center`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: Control Center after Companion closed
- **WHEN** a handle has both protocols, Companion has closed, MRP is open, and `control_center` is called
- **THEN** the call fails with `Error::Closed` and the MRP device gets no button event

#### Scenario: Click with both protocols open
- **WHEN** both protocols are open and `click(Key::Select)` is called
- **THEN** the click goes over Companion as one `_hidC` message, and no MRP button event is sent

#### Scenario: Click of a Companion-only key without Companion
- **WHEN** a handle with only MRP calls `click(Key::Power)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: Click after both protocols closed
- **WHEN** both protocols of a handle have closed and `click(Key::Select)` is called
- **THEN** the call fails with `Error::Closed`

### Requirement: Playback calls use MRP, else Companion
`play`, `pause`, `play_pause`, `next`, `previous`, `skip`, `begin_fast_forward`,
`end_fast_forward`, `begin_rewind` and `end_rewind` SHALL use MRP, else Companion, and `stop`
SHALL use MRP. What they do when the app does not list the command, and `play_pause` in the
screensaver, are in `playback-control`.

#### Scenario: Pause without MRP
- **WHEN** a handle has only Companion and `pause` is called
- **THEN** the pause goes over Companion

### Requirement: Some calls use MRP only
`seek`, `set_shuffle`, `set_repeat`, `cycle_shuffle`, `cycle_repeat`, `set_playback_rate`,
`set_rating`, `set_liked`, `set_disliked`, `enable_language`, `disable_language`,
`disable_subtitles`, `next_chapter`, `previous_chapter`, `play_queue_item`, `artwork` and
`set_muted` SHALL use MRP only. `volume` SHALL give the MRP volume receiver, and `None` when the
handle has no MRP client.

#### Scenario: Volume receiver without MRP
- **WHEN** a handle has only Companion and `volume` is called
- **THEN** it returns `None`

### Requirement: set_volume uses MRP, else Companion
`set_volume` SHALL use MRP, else Companion. The volume behavior is in `volume-and-outputs`.

#### Scenario: Volume after MRP closed
- **WHEN** MRP has closed, Companion is open, and `set_volume(0.5)` is called
- **THEN** the volume goes over Companion

### Requirement: Some calls use Companion only
`power_state`, `turn_on`, `turn_off`, `launch_app`, `open_url`, `apps`, `accounts`,
`switch_account`, `text`, `text_field`, `set_text`, `append_text`, `clear_text`, `delete_text`,
`swipe`, `swipe_direction`, `tap` and `toggle_captions` SHALL use Companion only.
`last_power_state`, `siri_enabled`, `guide_supported` and `media_controls` SHALL read only an
open Companion connection, and give `AttentionState::Unknown` or `None` without one.

#### Scenario: Siri setting after Companion closed
- **WHEN** Companion has closed and `siri_enabled` is called
- **THEN** it returns `None`

#### Scenario: Swipe by direction without Companion
- **WHEN** a handle with only MRP calls `swipe_direction`, with any distance, also 0.0
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: Tap without Companion
- **WHEN** a handle with only MRP calls `tap`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and no Select key goes over MRP

#### Scenario: A text call without Companion
- **WHEN** a handle with only MRP calls `text_field` or `delete_text(1)`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

#### Scenario: Captions toggle without Companion
- **WHEN** a handle with only MRP calls `toggle_captions`
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)` and nothing is sent

### Requirement: Siri, now playing and the handle calls
The protocol of `start_siri` is in `siri-voice-input`. `now_playing`, `now_playing_known` and
`wait_now_playing_known` SHALL use MRP with Companion merged in, else the one protocol of the
handle; see `merged-now-playing`. `refresh`, `close`, `closed`, `closed_protocol` and
`is_connected` SHALL use each protocol client of the handle (`closed_protocol`: only the open
ones).

#### Scenario: Now playing without MRP
- **WHEN** the handle has only Companion and the device reports a playing title over Companion
- **THEN** the value of `now_playing` has that title

### Requirement: NotConnected names a protocol the handle has no client for
A call that needs a protocol for which the handle has no client SHALL fail with
`Error::NotConnected` and that `Protocol`, and SHALL send nothing: `Protocol::Mrp` for the calls
that use MRP only and `Protocol::Companion` for the calls that use Companion only. A call that
needs a protocol whose client has closed SHALL fail with `Error::Closed` instead.

#### Scenario: MRP call without MRP
- **WHEN** a handle has only Companion and `set_muted(true)` is called
- **THEN** the call fails with `Error::NotConnected(Protocol::Mrp)`

#### Scenario: MRP call after MRP closed
- **WHEN** MRP connected and then closed, and `seek(10.0)` is called
- **THEN** the call fails with `Error::Closed`, not with `Error::NotConnected`

### Requirement: Argument errors come before state errors
A call with an argument that is not valid SHALL fail with `Error::InvalidArgument` before the
library checks the connection or the device state, so the same argument gives the same error on
every protocol and in every state.

#### Scenario: NaN volume on a device without volume control
- **WHEN** MRP reports that the device cannot change the volume and `set_volume(f32::NAN)` is called
- **THEN** the call fails with `Error::InvalidArgument(Argument::Volume)`, not with `Error::VolumeNotAvailable`

#### Scenario: NaN position without MRP
- **WHEN** a handle has only Companion and `seek(f64::NAN)` is called
- **THEN** the call fails with `Error::InvalidArgument(Argument::Position)`

### Requirement: refresh asks each protocol of the handle
`AppleTv::refresh` SHALL ask each protocol client of the handle at the same time, also one that
has closed, and SHALL NOT ask a protocol that did not connect. It SHALL fail when a protocol fails,
with the Companion error when both fail. An error answer from the device SHALL count as success.
After an error other than `Error::Closed`, for example `Error::NoAnswer`, both protocols can still
be open; a caller should check `is_open`.

#### Scenario: MRP does not answer
- **WHEN** Companion answers and MRP gives no answer within `timeout`
- **THEN** `refresh` fails with `Error::NoAnswer` and Companion was still asked

#### Scenario: A closed protocol
- **WHEN** MRP has closed and `refresh` is called
- **THEN** `refresh` fails with `Error::Closed`

### Requirement: MRP refresh asks for the current item
`mrp::Client::refresh` SHALL request the current item of the active player and return when the
answer arrives. Unless the device answered with an error, the MRP now playing value SHALL hold
the answer when the call returns. Before MRP sent its first now playing value, the answer can
reach that value up to about 0.5 s after the call returns. An answer without an item SHALL clear
the item.

#### Scenario: Answer without an item
- **WHEN** MRP sent its first now playing value and the device answers the refresh request without an item
- **THEN** the MRP now playing value has no item when `refresh` returns

### Requirement: Companion refresh checks the connection only with a fetch the device answers
`companion::Client::refresh` SHALL ask for the media control flags: with
`FetchMediaControlStatus` in the status form, and with the `_iMC` registration in the legacy
form (see `playback-control`). It SHALL also send the now playing fetch, or the power state
fetch when the now playing fetch of the connect got no answer in time, or no fetch when neither
got an answer. `refresh_checks_connection` SHALL be false only in the last case, and SHALL NOT
change after the connect.

#### Scenario: Device without a now playing answer
- **WHEN** the device did not answer the now playing fetch during connect but answered the power state fetch
- **THEN** `refresh` sends the power state fetch, not the now playing fetch, and `refresh_checks_connection` is true

#### Scenario: Device answers neither fetch
- **WHEN** the device answered neither fetch during connect
- **THEN** `refresh` only asks for the flags and does not wait for an answer, and `refresh_checks_connection` is false

#### Scenario: Refresh in the status form
- **WHEN** the connection uses the status form and the caller calls `refresh`
- **THEN** the device gets `FetchMediaControlStatus` and no `_interest` event for `_iMC`

#### Scenario: Refresh in the legacy form
- **WHEN** the connection uses the legacy form and the caller calls `refresh`
- **THEN** the device gets an `_interest` event that registers `_iMC`, and no `FetchMediaControlStatus`

#### Scenario: The flags request cannot be queued
- **WHEN** the outbox is full and the caller calls `refresh`
- **THEN** `refresh` fails with `Error::QueueFull` in both forms and sends no fetch

### Requirement: A late answer during connect counts as no answer
For the choice of the refresh fetch, an answer that came after the time limit of the connect step
SHALL count as no answer. That limit is the step limit of the connect try, as
`connection-lifecycle` defines it. The choice SHALL hold until the next connect.

#### Scenario: Late now playing answer
- **WHEN** the device answers the now playing fetch of the connect after the connect step time limit
- **THEN** `refresh` does not send the now playing fetch

### Requirement: Companion refresh returns with the now playing answer
Unless the device answered with an error, the Companion now playing value SHALL hold the answer
to the now playing fetch of `companion::Client::refresh` when the call returns. The device may not
send a paused item; then the value stays as it was. The call SHALL NOT wait for the flags, which
come as an `Event::MediaControl` (from `_iMC` in the legacy form, from the
`FetchMediaControlStatus` answer in the status form). A flags fetch without an answer SHALL NOT
count toward `max_silent_timeouts`.

#### Scenario: Now playing answer
- **WHEN** the device answers the now playing fetch of `refresh` with an item
- **THEN** the Companion now playing value has that item when `refresh` returns

#### Scenario: Flags in the legacy form
- **WHEN** the connection uses the legacy form and the device sends `_iMC` after the registration of `refresh`
- **THEN** the receivers of `events()` get one `Event::MediaControl`, and `refresh` did not wait for it

#### Scenario: Flags in the status form
- **WHEN** the connection uses the status form and the device answers the `FetchMediaControlStatus` of `refresh` after `refresh` returned
- **THEN** the receivers of `events()` get one `Event::MediaControl`

#### Scenario: The flags fetch gets no answer
- **WHEN** the connection uses the status form, `max_silent_timeouts` is 1, and the device answers the now playing fetch of `refresh` but not `FetchMediaControlStatus`
- **THEN** `refresh` returns `Ok` and the connection stays open

#### Scenario: Two refresh calls
- **WHEN** the connection uses the status form, the caller calls `refresh` two times, and the device answers only the second `FetchMediaControlStatus`, with `MediaControlFlags` 0x0003
- **THEN** `media_controls` has `PLAY` and `PAUSE` set, and the receivers of `events()` get one `Event::MediaControl`

### Requirement: closed returns when one protocol closes
`AppleTv::closed` SHALL return when one of the connected protocols closes, with the error that
closed it, or `None` after `close`. After `close`, it can still return the errors that
`connection-lifecycle` lists for `closed` after `close`, or the error of a protocol that closed
before `close`. It SHALL return at once when a protocol is already closed. The other protocol
SHALL stay connected.

#### Scenario: MRP closed by the device
- **WHEN** the device closes the MRP connection
- **THEN** `closed` returns `Some` with `Error::Disconnected` and Companion stays open

#### Scenario: Closed by the caller
- **WHEN** the caller calls `close` and the device closes cleanly
- **THEN** `closed` returns `None`

### Requirement: closed_protocol waits only on open protocols
`AppleTv::closed_protocol` SHALL wait only on the protocols that are open at the call, and
return the protocol that closed with its reason. It SHALL return `None` at once when no protocol
is open.

#### Scenario: One protocol already closed
- **WHEN** MRP has closed, Companion is open, and `closed_protocol` is called
- **THEN** it waits until Companion closes and returns `Protocol::Companion` with its reason

### Requirement: close closes all protocols
`AppleTv::close` SHALL close the Companion and the MRP client at the same time and return when
both are closed. It SHALL fail with the Companion error, else the MRP error. The close of each
client SHALL follow the capability `connection-lifecycle`, so when the device does not read, the
call can take as long as the slower client close.

#### Scenario: Close a handle with both protocols
- **WHEN** a caller calls `close` on a handle with both protocols open
- **THEN** both connections close and `is_open` is false for both

### Requirement: Protocol can get new protocols
`Protocol` SHALL name the protocols of a handle, `Companion` and `Mrp`. It SHALL be
`#[non_exhaustive]`, so a new protocol is not a breaking change, and a `match` on `Protocol`
outside the crate needs a wildcard arm.

#### Scenario: Match without a wildcard arm
- **WHEN** code outside the crate matches `Protocol` with arms for `Companion` and `Mrp` only
- **THEN** the code does not compile

### Requirement: app_details uses Companion only
`AppleTv::app_details` SHALL use Companion only. On a handle without a Companion client it
SHALL fail with `Error::NotConnected(Protocol::Companion)` and SHALL send nothing.

#### Scenario: A handle with MRP only
- **WHEN** a handle has only MRP and `app_details(0)` is called
- **THEN** the call fails with `Error::NotConnected(Protocol::Companion)`, and the device gets no message for it

### Requirement: toggle_captions reads the Companion caption state
`AppleTv::toggle_captions` SHALL read the caption state from the Companion now playing value,
not from the merged one. A merged value without a caption state SHALL NOT make the call fail,
and a closed Companion connection SHALL NOT move the call to MRP. What it sends is in
`playback-control`.

#### Scenario: Companion has closed
- **WHEN** Companion connected and then closed, MRP is open, and `toggle_captions` is called
- **THEN** the call fails with `Error::Closed` and nothing is sent over MRP

#### Scenario: Both protocols open
- **WHEN** both protocols are open, Companion reported captions off, and `toggle_captions` is called
- **THEN** the request goes over Companion and MRP gets no command

#### Scenario: The merged value has no caption state
- **WHEN** both protocols are open, MRP and Companion report different titles, Companion reported captions off, and `toggle_captions` is called
- **THEN** the device gets `ToggleCaptions` with `CaptionsEnabled` "YES", and the call does not fail with `Error::CaptionsUnknown`

### Requirement: play_apple_music_songs uses MRP only
`AppleTv::play_apple_music_songs` SHALL use MRP only. The argument checks of the call SHALL come
before the check for an MRP client. The behavior of the call is in `playback-control`.

#### Scenario: Handle without MRP
- **WHEN** a handle has only Companion and `play_apple_music_songs` is called with one song and `start` 0
- **THEN** the call fails with `Error::NotConnected(Protocol::Mrp)`

#### Scenario: Empty list on a handle without MRP
- **WHEN** a handle has only Companion and `play_apple_music_songs` is called with no songs
- **THEN** the call fails with `Error::InvalidArgument(Argument::Songs)`
