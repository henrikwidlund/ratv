# Design

## Context

See proposal.md - Why. This change records existing code; nothing is built.

Current State Analysis, measured at commit `eb855fe`:

- **MRP value** (`crates/ratv-mrp/src/player.rs`, tests start at line 1622):
  `NowPlaying` with 57 public fields (124-258) and its helpers (260-508); free helpers
  `listed` (514), `skip_interval` (528), `position` (546), `subtitle_state` (589),
  `chapter_index` (618), `next_chapter_start` (634), `previous_chapter_start` (647),
  `next_chapter_jump` (662), `previous_chapter_jump` (683), `language_index` (706),
  `same_rate` (801). State and rate rules: `rate_for` (743), `Player::playback_state` (969),
  `Player::rate` (988, the tvOS 27.2 item rate 0 rule). Times: `times` (753); values that are
  not finite: `finite` (772), `drop_non_finite` (782). Older state ignored: `Player::set_state`
  (853-859). Pushed queues: `Player::set_queue` (880), `keep_details` (1405). Item updates:
  `Player::update_items` (914). `NowPlayingState` (1032), `apply` (1050), active app from the
  player message (1101-1114, tvOS 27.2.1), `player_without_item` (1182), `now_playing` (1193).
  Stored data does not hold the receive buffer: `strip` (1352), `strip_commands` (1379),
  `own_info_data` (1389). Apple TV app archive: `AdditionalMetadata` (1515-1578). Command
  lookups: `enabled` (1596), `command_info` (1605).
- **MRP task** (`crates/ratv/src/mrp.rs`): `FIRST_VALUE_WAIT` 0.5 s (80), `QUEUE_LENGTH` 10 (349),
  `Client::now_playing` (790), `UPDATES_ID` and `ITEM_ID` (1447, 1450), `FirstValue` (1454), `State`
  (1464), `State::apply` (1510), `item_changed` (1554), `item_missing` (1567), `send_requests`
  (1590), `first_ready` (1621), `publish_first` (1629), `publish` (1640), the timer in `run_inner`
  (1761, 1771), one publish per read (1822). Request builders in `crates/ratv-mrp/src/messages.rs`:
  `playback_queue_request` (397), `playback_queue_item` (487), `playback_queue_details` (499).
- **Companion value** (`crates/ratv-companion/src/now_playing.rs`): `FetchNowPlaying` (16),
  `PlaybackState` (30), `NowPlaying` (68), `apply` (102), `position` (190), `known_duration`
  (218). Archive UID resolve, with UID 0 (`$null`) as not set:
  `crates/ratv-codec/src/bplist.rs:440`.
- **Companion client** (`crates/ratv/src/companion/client.rs`): known states `NP_UNKNOWN`,
  `NP_KNOWN`, `NP_UNREADABLE` (29-35), `Shared::fetches_answered` (311), event registration and
  fetch at connect (480-497, 515), `Client::now_playing` (797), event dispatch (1596-1613).
- **Merge** (`crates/ratv/src/now_playing.rs`, tests start at line 602): `Merger`
  (27), `companion_known` (61), `FIRST_MRP_APP_WINDOW` 2 s (91), `Fields` (97), `Merger::fields`
  (171), `combine` (233, the empty value at 284-300), `note_mrp` (306), `from_companion` (332),
  `MergeTask` (353), `spawn` (383), `Known` (507), `update` (543), `publish` (587).
- **Handle** (`crates/ratv/src/apple_tv.rs`): `assemble` starts one merge task when Companion is
  there (585-603), `now_playing` (739), `now_playing_known` (761), `wait_now_playing_known` (772),
  `artwork` (796), `need_mrp` (674).
- **Artwork** (`crates/ratv-mrp/src/artwork.rs`): `Artwork` (11), `artwork` (24), `sniff` (56);
  `NowPlaying::artwork_url_sized` (`player.rs:288`), `artwork_id` (`player.rs:1244-1249`),
  `Client::artwork` (`crates/ratv/src/mrp.rs:1158`, size 0 sent as -1).

Tests that cover the capabilities:

- Unit tests: 44 in `crates/ratv-mrp/src/player.rs` (for example `rate_changes_state`,
  `playing_with_metadata_rate_zero`, `current_auto_subtitles_not_added`, `duplicate_commands`,
  `non_finite_values_dropped`, `active_client_from_player_without_client_message`,
  `details_kept_after_pushed_queue`, `artwork_id`); 3 in
  `crates/ratv-companion/src/now_playing.rs` (`full_then_partial`,
  `invalid_events_change_nothing`, `known_duration_is_above_zero`); 3 in
  `crates/ratv-mrp/src/artwork.rs`; 45 in `crates/ratv/src/now_playing.rs` (for example
  `idle_home_gives_an_empty_value`, `new_app_after_home_is_shown_when_it_plays`,
  `rate_change_without_position_keeps_the_position`, `known_flag`, `update_allocations`).
- Fake device tests: `crates/ratv/tests/mrp.rs` (`session` with `artwork(300, 0)`,
  `paused_item_requested`, `paused_item_requested_once`, `missing_item_requested_again`,
  `first_value_sent_at_limit`, `first_value_at_limit_without_item_reply`,
  `now_playing_known_after_first_state`); `crates/ratv/tests/companion.rs`
  (`now_playing_read_when_connecting`, `first_now_playing_event_is_a_change`,
  `apple_tv_now_playing_wait_ends_on_close`, `apple_tv_now_playing_wait_ends_at_limit`,
  `apple_tv_now_playing_wait_ends_on_data`, `apple_tv_refresh_answer_alone_is_not_known`);
  `crates/ratv/tests/both.rs` (`joined_mrp_is_known_with_its_first_value`,
  `both_are_known_when_nothing_plays`, `mrp_alone_is_known_when_nothing_plays`).
- Allocation tests: `crates/ratv-mrp/tests/allocations.rs` (`now_playing_state_update`,
  `item_with_known_info_data`, `now_playing_helpers`); `update_allocations` in
  `crates/ratv/src/now_playing.rs`; `dispatch_allocations` in
  `crates/ratv/src/companion/client.rs`. Bench: `crates/ratv-mrp/benches/mrp.rs`.
- Fuzz targets: `fuzz/fuzz_targets/mrp.rs` (now playing state, helpers, `artwork`,
  `artwork_url_sized`), `fuzz/fuzz_targets/archive.rs` (Companion now playing archive and the
  MRP info archive).
- Device check: the examples `remote`, `mrp`, `item_probe` and `refresh_probe` in
  `crates/ratv/examples` print the now playing values of a real device.

## Goals / Non-Goals

**Goals:**

- Record what a caller observes today: values, helpers, when a value is sent, the known flag.

**Non-Goals:**

- Playback commands that use these values (`playback-control`), the Companion connection
  (`companion-connection`), the MRP connection (`mrp-connection`), `refresh` and the protocol
  table of `AppleTv` (`apple-tv-handle`), error types (`error-model`) and log lines
  (`logging-and-privacy`). They are linked by name.
- A signal for the Home Screen. The device sends none (maintainer device tests with no public
  record); the empty value is the closest fact.

## Decisions

- **One spec per source of data.** `mrp-now-playing` and `companion-now-playing` describe what
  each client gives on its own. `merged-now-playing` describes only the merge rules, so a
  caller of one protocol client reads one spec. Alternative: one large now playing spec.
  Rejected: more than 50 requirements in one place, and the protocol clients are public API on
  their own.
- **The helper functions of `NowPlaying` are in `mrp-now-playing`.** `playback-control` uses
  `supports`, `listed`, `accepts_rate` and the chapter jumps and links here.
- **Artwork is its own capability.** It has its own call, its own error case and URL rules, and
  takes data from both protocols.
- Durable decisions are ADRs 0022 to 0025 (see adr.md).

## Risks / Trade-offs

Failure Mode Analysis (parsers of device data, the merge task):

- [Device sends NaN or infinite numbers] → dropped in both values; a NaN would count as a change
  on each update.
- [Device sends an archive that cannot be read] → Companion: the event changes nothing; MRP: the
  extra Apple TV app fields are not set. Both fuzzed.
- [A stored MRP item keeps the whole receive buffer in memory] → unused fields are cleared and
  the info archive is copied (`strip`, `own_info_data`); tested in
  `stored_items_do_not_hold_the_receive_buffer`.
- [Device state at connect is late] → the first MRP value is sent after 0.5 s, empty; the merged
  value can then be empty and known until the state comes.
- [The merge task outlives the handle] → aborted when the last clone drops (`MergeTask::drop`).
- [A caller holds a `borrow()` of one now playing receiver while it borrows another] → the merge
  reads them while it writes; the rustdoc of `AppleTv::now_playing` says to keep borrows short.

Differences between docs and code found while writing: none that change behavior.

- The rustdoc of `NowPlaying::state` says `None` "for a paused player whose item is not known
  yet"; the code also gives `None` when the item is known but has no metadata (`player.rs:972`).
- The tvOS version that does not always send the client message: the spec `mrp-now-playing`
  says 27.2 and 27.2.1; the code comment at `player.rs:1108` says 27.2.1; commit `b3537ec`
  says 27.2. The spec keeps both versions.
- The Companion client keeps its last state once one came (`crates/ratv-companion/src/now_playing.rs`,
  `apply`). So "Companion has no state and no title" after it sent a state cannot happen. The
  spec `merged-now-playing` follows the branches of `Merger::combine`
  (`crates/ratv/src/now_playing.rs`). The value is empty when MRP sent its first value, MRP has
  no title, Companion reports Stopped or has no state and no title and counts as seen, and no
  new MRP app plays. Companion counts as seen when it sent a state or a title, when its value
  was known when the handle was made (`Merger::companion_known`), or at the first Companion
  change after that (`Known::check` calls `Merger::companion_known_late`). The Companion value
  is known when the fetch at connect got an answer without an error and no event that could not
  be read came first, or at the first now playing event that can be read
  (`crates/ratv/src/companion/client.rs`, `NP_UNREADABLE`). An MRP app is new when MRP names it
  after the last change of the Companion state or title and after Companion counted as seen;
  a change of the Companion rate or of the MRP state alone does not count. At the start, a
  first MRP app within 2 s is not new. The value is not empty when MRP has not sent its first
  value, MRP has a title, Companion reports a state other than Stopped, Companion has a title
  but no state, or Companion has no state and no title and does not count as seen. The
  comments in `combine` and in the test `idle_home_gives_an_empty_value` and
  `docs/ARCHITECTURE.md` ("Now playing") still use the wording "no state and no title".

## Migration Plan

Nothing to migrate. Verification target: `openspec validate now-playing --strict`. The tests
listed in Context already cover the requirements with all features.
