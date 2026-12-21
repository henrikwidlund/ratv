# Spec Delta

## MODIFIED Requirements

### Requirement: Fast skips while paused build on the last seek
A skip while paused that comes shortly after the last seek of `skip`, `seek` or a chapter call
that seeks, while the reported position has not left the range of these seeks, SHALL build on the
target of the last seek. A seek that fails or is canceled, a key or touch call, a playback call
that can move the position, except a chapter call that seeks, a new item and a skip or seek while
not paused SHALL end this, so the next skip starts from the report.

#### Scenario: Three fast skips
- **WHEN** the item is paused at 100 s and the caller calls `skip(10.0)` three times in a row
- **THEN** the library seeks to 110 s, 120 s and 130 s

#### Scenario: Play between skips
- **WHEN** the item is paused at 100 s and stays paused, and the caller calls `skip(10.0)`, `play`
  and `skip(10.0)`
- **THEN** both skips seek from the reported position

## ADDED Requirements

### Requirement: A chapter seek while paused starts the chain of skips
When `next_chapter` or `previous_chapter` seeks to a chapter start, it SHALL act as `seek`: a skip
while paused that comes shortly after it SHALL build on the chapter start, as in "Fast skips while
paused build on the last seek". A chapter call that sends the chapter command SHALL end the chain,
so the next skip starts from the report.

#### Scenario: Skip after a chapter seek
- **WHEN** the item is paused at 100 s, the chapters start at 0, 60 and 120 s, the app does not
  list `PreviousChapter`, and the caller calls `previous_chapter` and right after it `skip(10.0)`
- **THEN** the library seeks to 60 s and then to 70 s

#### Scenario: Skip after a chapter command
- **WHEN** the item is paused at 100 s, the app lists `NextChapter`, the reported position stays
  100 s, and the caller calls `skip(10.0)`, `next_chapter` and `skip(10.0)` right after each other
- **THEN** the library seeks to 110 s, sends `NextChapter` and seeks to 110 s again
