# Proposal

## Why

This backfill records the now playing behavior that the library has at commit `eb855fe`, so that
later changes are specified against it. It adds no new code.

## What Changes

- Specs for the now playing value of MRP, the now playing value of Companion, the merged value
  of `AppleTv` with its known flag, and the artwork of the current item, as the code does it
  today.
- ADRs 0022 to 0025 for the lasting decisions behind it: MRP as the base with Companion merged
  in, tvOS quirks handled only with device evidence, the library reports facts and hosts own
  their display rules, and performance first with measured allocations.

## Capabilities

### New Capabilities

- `mrp-now-playing`: the now playing value built from MRP messages, its helpers (position,
  rates, speeds, skip interval, languages, subtitles, chapters, commands), and when the MRP
  client sends it and asks for more data.
- `companion-now-playing`: the now playing value read from the Companion now playing events.
- `merged-now-playing`: `AppleTv::now_playing`, which merges both, the empty value after Home,
  `now_playing_known` and `wait_now_playing_known`, and the merge task.
- `artwork`: the image of the current item: `artwork`, `artwork_url_sized`, `artwork_id`, the
  Companion image and its MIME type.

### Modified Capabilities

None.

## Impact

None (documentation only).

Protocol messages the behavior depends on: MRP `SET_STATE`, `UPDATE_CONTENT_ITEM`,
`SET_NOW_PLAYING_CLIENT`, `SET_NOW_PLAYING_PLAYER`, `UPDATE_CLIENT`, `UPDATE_PLAYER`,
`REMOVE_CLIENT`, `REMOVE_PLAYER`, `SET_DEFAULT_SUPPORTED_COMMANDS`, `PLAYBACK_QUEUE_REQUEST` and
`CLIENT_UPDATES_CONFIG`; the Companion event `NowPlayingInfo` (field `NowPlayingInfoKey`) and the
request `FetchCurrentNowPlayingInfoEvent`. tvOS versions that the code and its commits
name: 27.2 (Apple TV app item rate 0, automatic subtitles not listed), 27.2 and 27.2.1 (client
message not always sent), 27.2.1 (first MRP value before the state of the connect). No new
dependencies.
