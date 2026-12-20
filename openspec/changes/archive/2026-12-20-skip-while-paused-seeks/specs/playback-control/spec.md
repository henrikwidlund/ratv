## ADDED Requirements

### Requirement: Skip seeks while paused
By default (`ClientOptions::seek_skips_while_paused`), while the item is paused, its position is
known, MRP is open and the app lists `SeekToPlaybackPosition`, `skip` SHALL seek to the position
plus the seconds, at least 0 and at most the length when it is known and above 0. Apps in
`skip_only_apps` SHALL keep the skip. With the option off, `skip` SHALL act as while playing.
This rule SHALL come before the other rules of `skip`.

#### Scenario: One skip while paused
- **WHEN** the item is paused at 100 s and the caller calls `skip(10.0)`
- **THEN** the library seeks to 110 s and sends no skip command

#### Scenario: Option off
- **WHEN** the option is off, the item is paused at 100 s and the caller calls `skip(-10.0)`
- **THEN** the library sends `SkipBackward` and no seek

### Requirement: Fast skips while paused build on the last seek
A skip while paused that comes shortly after the last seek of `skip` or `seek`, while the reported
position has not left the range of these seeks, SHALL build on the target of the last seek. A seek
that fails or is canceled, a key or touch call, a playback call that can move the position, a new
item and a skip or seek while not paused SHALL end this, so the next skip starts from the report.

#### Scenario: Three fast skips
- **WHEN** the item is paused at 100 s and the caller calls `skip(10.0)` three times in a row
- **THEN** the library seeks to 110 s, 120 s and 130 s

#### Scenario: Play between skips
- **WHEN** the item is paused at 100 s and stays paused, and the caller calls `skip(10.0)`, `play`
  and `skip(10.0)`
- **THEN** both skips seek from the reported position

### Requirement: Clones share the seeks of skips while paused
The clones of a handle SHALL share what a skip while paused builds on. A handle from
`connect_missing` with a new MRP connection SHALL start without it.

#### Scenario: Skip on a clone
- **WHEN** the item is paused at 100 s and the caller calls `skip(10.0)` on a handle and right
  after it on a clone of the handle
- **THEN** the library seeks to 110 s and 120 s
