# Design

## Context

See proposal.md - Why. This change records behavior that exists; it builds nothing.

Current State Analysis, measured at commit `eb855fe`:

**Keys and touch**

- `Key` (20 keys) and its two mappings: `Key::hid` and `Key::button` in
  `crates/ratv/src/apple_tv.rs:144`, `:171`, `:196`. `TopMenu` has no HID command; `Guide`,
  `PageUp`, `PageDown`, `Screensaver`, `ChannelUp` and `ChannelDown` have no MRP button.
- Routing: `AppleTv::route` (`apple_tv.rs:683`) picks the open client, else the preferred one;
  `key_route` (`apple_tv.rs:703`) prefers Companion and names the missing protocol.
- Key calls: `press`, `double_tap`, `app_switcher`, `context_menu`, `control_center`, `hold`,
  `key_down`, `key` at `apple_tv.rs:803` to `:878`. `KeyHold` at `apple_tv.rs:231`.
- Companion buttons: `button`, `press`, `button_down`, `double_tap`, `hold` at
  `crates/ratv/src/companion/client.rs:853` to `:924`; `ButtonHold` and its drop at
  `client.rs:1346` to `:1410`. The outbox limit and the messages that skip it are documented at
  `client.rs:55` to `:63`.
- MRP buttons: `release`, `button`, `press`, `button_down`, `double_tap`, `hold` at
  `crates/ratv/src/mrp.rs:966`, `:1047` to `:1095`; `ButtonHold` at `mrp.rs:1348` to `:1395`.
  HID usages in `crates/ratv-mrp/src/hid.rs:38`, the event at `hid.rs:63`.
- Companion HID codes in `crates/ratv-companion/src/message.rs:261` (`HidCommand`, 1 to 19)
  and the `_hidC` message at `message.rs:295`.
- Touch: `touch`, `touch_event`, `swipe`, `tap` at `client.rs:1171` to `:1245`; the lift guard
  `Touching` at `client.rs:1422` and `:1439`. Timing in `crates/ratv/src/touch.rs`: `STEP` 16 ms
  (`:8`), `TAP_HOLD` 100 ms (`:11`), `path` (`:22`), `swipe` (`:39`). Touch area 1000 by 1000 in
  `message.rs:672`; `_hidT` event at `message.rs:725`.

**Playback**

- `ClientOptions::state_wait` (`crates/ratv/src/options.rs:82`, default 1 s at `:162`) and
  `skip_only_apps` (`options.rs:95`, default `com.disney.disneyplus` at `:163`).
- `Support`, `media_route`, `wait_for_commands`, `wait_for_state`, `playback`, `toggle` at
  `apple_tv.rs:297`, `:881`, `:909`, `:936`, `:972`, `:998`.
- `play` `:1008`, `pause` `:1022`, `play_pause` `:1053`, `leave_screensaver` `:1091`, `next`
  `:1108`, `previous` `:1114`, `stop` `:1120`, `seek` `:1139`, `skip` `:1148`, `seek_instead`
  `:1184`, fast forward and rewind `:1200` to `:1336` with the scrub state `Scrubs` at `:317`,
  shuffle and repeat `:1341` to `:1385`, chapters `:1395` to `:1429`, languages `:1433` to
  `:1467`, queue `:1470`, rate `:1501`, rating, like and dislike `:1509` to `:1522`.
- The wake claim of `play_pause`: `WakeClaim` (`apple_tv.rs:23`), `claim_wake` and `undo_wake`
  (`client.rs:1088`, `:1100`).
- MRP commands: `command`, `seek`, `skip`, `set_shuffle`, `set_repeat`, `run_command` at
  `mrp.rs:1098` to `:1145`; `set_playback_rate` `:1213`; `disable_subtitles` `:1258`;
  `play_queue_item` `:1271`. Message builders in `crates/ratv-mrp/src/messages.rs:82` to `:282`.
- Command list lookups (owned by `mrp-now-playing`, used here): `NowPlaying::listed_rate`,
  `supports`, `listed`, `skip_interval` at `crates/ratv-mrp/src/player.rs:448`, `:469`, `:477`,
  `:488`; chapter jumps at `player.rs:662` and `:683`.
- Companion media controls: `MediaControl` codes at `message.rs:316`; `Client::media` at
  `client.rs:930`.

**Companion services**

- `power_state` `client.rs:1001`, `last_power_state` `:1077`, `power_event` `:274`,
  `wake_wait` `:291`, `power_fetched` `:341`, `WAKE_AFTER_SLEEP` 6 s at `:54`, `turn_on` `:1261`,
  `turn_off` `:1270`.
- Connect fetches (attention state, supported actions, system info for Siri) at
  `client.rs:470` to `:529`; event handling for `ScreenChanged`, `SiriStatus`,
  `SystemStatus` and `MediaControl` at `client.rs:1618` to `:1633`.
- `launch_app`, `open_url`, `apps`, `accounts`, `switch_account` at `client.rs:972` to `:999`;
  parsing in `message.rs:413` to `:524`.
- Text input: `text`, `set_text`, `append_text`, `clear_text`, `edit_text`, `text_session` at
  `client.rs:1110` to `:1166`; `queue_events` (both or neither) at `client.rs:708`; archive code
  in `crates/ratv-companion/src/text_input.rs:27`, `:79`, `:90`.
- `AppleTv` wrappers: `apple_tv.rs:1556` to `:1651` and the flags at `:1679` to `:1698`.

**Volume and outputs**

- Argument check `volume_level` at `crates/ratv/src/lib.rs:99`.
- `AppleTv::set_volume` `apple_tv.rs:1478`, `set_muted` `:1527`, `check_volume` `:1535`,
  `volume` `:791`.
- MRP: `set_volume` `mrp.rs:1172`, `check_volume` `:1180`, `set_muted` `:1195`, output calls
  `:1279` to `:1314`, `own_output_uid` `:777`, the volume queries `encode_volume_queries`
  `:605`, at connect `:721`, after a UID change `apply_shared` `:1543` and `:1608`.
- `VolumeState` in `crates/ratv-mrp/src/volume.rs`: `output_device_uid` `:46`,
  `own_output_uid` `:54`, `set_device` `:88`, `apply` `:117`, `update_output_devices` `:183`,
  `level` `:240`. Output messages in `messages.rs:290` to `:383`.
- Companion: `volume` and `set_volume` at `client.rs:950` and `:966`; `volume_response` at
  `message.rs:375`.

**Tests that cover these capabilities**

- `crates/ratv/tests/companion.rs`: `session_commands`, `hold_released_when_canceled`,
  `hold_released_when_canceled_in_sleep`, `double_tap_sends_two_clicks`,
  `button_hold_released_by_release_and_drop`, `button_hold_keeps_connection`,
  `screensaver_hold_does_not_wait`, `button_hold_released_when_outbox_full`,
  `release_queued_when_outbox_full`, `press_not_written_sends_no_release`,
  `swipe_lifted_when_canceled`, `swipe_lifted_when_move_not_queued`,
  `nan_touch_coordinate_is_sent_as_zero`, `no_text_field`, `turn_on_waits_after_turn_off`,
  `turn_on_waits_after_asleep_event`, the power state tests from `power_state_read_when_connecting`
  to `unknown_fetch_answer_is_not_stored`, `media_control_event_updates_state`,
  `siri_status_event_updates_state`, `late_screen_fetch_answer_not_sent`, `volume_limited`, and
  the `play_pause_*` screensaver tests.
- `crates/ratv/tests/mrp.rs`: `invalid_numbers_not_sent`, `listed_rate_sent`,
  `volume_not_available`, `apple_tv_volume_argument_first`, `apple_tv_chapters_and_subtitles`,
  `apple_tv_uses_supported_commands`, `release_queued_when_outbox_full`,
  `volume_uses_uid_of_last_device_info`, `volume_asked_again_after_uid_change`,
  `rewind_end_after_failed_skip`, `shuffle_and_repeat_need_listed_command`,
  `from_clients_waits_from_mrp_connect`, `rate_not_listed_without_commands`,
  `commands_come_late`, `hold_released_when_canceled`, `button_hold_*`.
- `crates/ratv/tests/both.rs`: `rewind_skips_when_commands_come_late`,
  `key_hold_releases_over_protocol_of_press`, `play_pause_in_screensaver_waits_for_command_list`,
  `wait_for_state_waits_for_command_list`, `wait_for_state_ends_after_state_wait`,
  `play_pause_without_companion_toggles`, `refused_commands_use_companion`.
- Unit tests: `key_mapping`, `support`, `scrubs_are_kept_per_direction_until_taken`
  (`apple_tv.rs`); `path_stays_between_ends`, `swipe_events` (`touch.rs`); `usages`
  (`hid.rs`); the `VolumeState` tests in `volume.rs`; `volume_level_limits` (`lib.rs`);
  `wake_waits_after_sleep` (`client.rs`).
- Fuzz targets: `mrp` (volume limits, unique output UIDs, chapter jumps, rates),
  `companion` (`Event::parse`, `text_input::session`, `volume_response`, `apps_response`,
  `accounts_response`, `attention_response`, `siri_enabled`) and `archive` (`Event::parse` of
  `SiriStatus`, `text_input::session`).
- On a device: the `remote` example (`crates/ratv/examples`) sends each command.

## Goals / Non-Goals

**Goals:**

- Specify the behavior that a caller can observe at `eb855fe`, with the values and errors of
  the code.

**Non-Goals:**

- The now playing values and their helpers (`mrp-now-playing`, `merged-now-playing`), Siri
  (`siri-voice-input`), the outbox and time limits (`connection-lifecycle`), and the error
  helpers (`error-model`). The specs here link to them by name.
- The examples, which are test tools.

## Decisions

The decisions behind this behavior are ADRs 0018 to 0021 (see adr.md). Two design points:

- **The command list decides, not the protocol.** Playback calls read the app's MRP command
  list and use the Companion media control or a key when the app does not list the MRP
  command. Alternative: always send the MRP command and let the app fail. Rejected: README
  "Notes about apps" shows that apps decide how they handle commands. Rejected (reconstructed):
  an app can also do something else with a command that it does not list (ADR 0020).
- **One guard type per hold.** A key held for an unknown time is a value (`KeyHold`,
  `ButtonHold`) whose drop queues the release. Alternative: only `key(key, down)`. Not chosen:
  it can leave a key held (commit `8c73ffe`, ADR 0021); it stays as a low-level call.

## Risks / Trade-offs

Differences found between the code and the docs, or gaps in the docs:

- [`AppleTv::key(Key::Screensaver, _)` and `companion::Client::button(HidCommand::Screensaver,
  _)` send a request and wait for an answer, but the device does not answer this button, as
  `button_down` and `ButtonHold::release` say. The call then ends with `Error::NoAnswer` after
  the timeout. The docs of `key` and `button` do not name this.] → The spec does not specify
  this case. Reported to the maintainer; not changed here.
- [`companion::Client::double_tap(HidCommand::Screensaver)` and
  `AppleTv::double_tap(Key::Screensaver)` send four requests and wait for four answers. The
  device does not answer this button, so the call ends with `Error::NoAnswer` after the timeout.
  The cause is the same as for `key` and `button` above.] → The spec does not specify this case.
  Reported to the maintainer; not changed here.

Failure modes of the specified behavior (public API, task shutdown):

- [A caller forgets to release a held key] → `KeyHold` and `ButtonHold` queue the release on drop.
- [The outbox is full when a key must be released] → releases skip the limit.
- [The protocol of a press closes before the release] → the release goes over the same protocol
  and fails with `Error::Closed`; it never goes over the other protocol, where it would release a
  key that was not pressed.
- [A wake from the screensaver fails] → the screensaver state comes back, so the next call
  presses `Menu` again.
- [An app lists fast forward or rewind but does not stop] → `skip_only_apps` and the skip-instead
  rule; a new app is handled by its command list first, else added to `skip_only_apps` by the caller
  or in the default (ADR 0020).

## Migration Plan

Nothing to migrate. Verification target: the tests listed in Context, with all features, and the
per-feature runs of `CONTRIBUTING.md`. `openspec validate remote-control --strict` checks the
structure of this change.
