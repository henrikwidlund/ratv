# companion-now-playing Specification

## Purpose

Gives a caller the now playing value that the Companion protocol sends: title, app, state, rate,
position, duration, artwork image and whether subtitles show. It is faster than MRP but has
less data, and it may not report an item that was paused before connect.

## Requirements

### Requirement: The now playing event is read from its archive
The Companion now playing value SHALL be read from the keyed archive in the `NowPlayingInfoKey`
field of each now playing event: state, rate, subtitles on or off, player id and image at the
top level, and title, bundle id, duration, elapsed time and its timestamp in the metadata.
Strings and data SHALL be read both as plain values and as archived `NSString` and `NSData`.

#### Scenario: Full event
- **WHEN** an event holds state 1, rate 1.0, an image and metadata with the title `Nocturne`, a duration of 200 and an elapsed time of 30
- **THEN** the value has state `Playing`, rate 1.0, the image in `artwork`, title `Nocturne`, duration 200 and elapsed 30

### Requirement: apply reports a change
`apply` SHALL return true when the value changed, else false. `player` is the player id, which
changes when another player or item becomes active. `app` is set only when the app sends its
bundle id. `duration` is 0 for a live stream and SHALL be kept as the app sends it, also below 0.

#### Scenario: Same event twice
- **WHEN** a caller applies the same event twice
- **THEN** the second `apply` returns `Ok(false)`

### Requirement: A partial event changes only what it holds
Except for the image (see "A full update without an image clears the image"), a top-level field that
an event does not hold, or holds as `$null`, SHALL keep its value. An event with metadata SHALL
replace all metadata fields: a metadata field that is missing or `$null` SHALL become `None`.

#### Scenario: Rate change only
- **WHEN** the value has a title and state Playing, and an event holds only the rate 0
- **THEN** the title and state stay and the rate is 0

#### Scenario: New metadata without a duration
- **WHEN** the value has a duration, and an event holds metadata with a title and no duration
- **THEN** `duration` is `None`

### Requirement: A full update without an image clears the image
An event with an image SHALL set `artwork` when the bytes differ from the stored image. An event
with metadata and no image SHALL clear `artwork`, because the device sends the image again with
every full update. An event without metadata and without an image SHALL keep `artwork`.

#### Scenario: Next item has no image
- **WHEN** the value has an image and an event with metadata and no image arrives
- **THEN** `artwork` is `None`

#### Scenario: Rate update
- **WHEN** the value has an image and an event holds only a rate
- **THEN** `artwork` keeps the image

### Requirement: State codes
The state codes 1 to 5 SHALL map to `Playing`, `Paused`, `Stopped`, `Interrupted` and `Seeking`,
the same values as in MRP. Any other code SHALL map to `Unknown`. `PlaybackState::code` SHALL
return the wire code of a state.

#### Scenario: Unknown code
- **WHEN** an event holds the state code 9
- **THEN** `state` is `Some(PlaybackState::Unknown)`

### Requirement: Numbers that are not finite clear their field
A duration, elapsed time, timestamp or rate that is not finite, and a rate too large for a 32-bit
float, SHALL set its field to `None`. The value SHALL never hold NaN.

#### Scenario: NaN rate
- **WHEN** an event holds the rate NaN
- **THEN** `rate` is `None`

### Requirement: The rate can lag behind the state
The value SHALL hold the rate as the device sends it. The device can send the old rate for a
short time after the state changes, so the rate can be 1 while the state is Paused. The merged
value of `AppleTv` uses 0 then (see `merged-now-playing`).

#### Scenario: Pause before the new rate
- **WHEN** the value has state Playing and rate 1.0, and an event holds only the state Paused
- **THEN** `state` is `Paused` and `rate` stays 1.0

### Requirement: An event that cannot be read changes nothing
`NowPlaying::apply` SHALL fail with `InvalidField("NowPlayingInfoKey")` when the event holds no
archive that can be read, and SHALL then change nothing. The client SHALL ignore such an event
and keep its value.

#### Scenario: Broken archive
- **WHEN** an event holds bytes that are not a binary plist
- **THEN** `apply` fails with `InvalidField("NowPlayingInfoKey")` and the value stays the same

### Requirement: Position and known duration
`position(now)` and `known_duration` SHALL follow the rules of the MRP helpers of the same name
in `mrp-now-playing`, with `now` in MRP time. So the position keeps growing while the state is
Paused until the rate is 0.

#### Scenario: Paused with the old rate
- **WHEN** the state is Paused, elapsed is 10 at timestamp 100, the rate is 1.0 and `now` is 102
- **THEN** `position(102.0)` is 12

### Requirement: The value starts from the fetch at connect
The Companion now playing value SHALL hold the answer to the now playing fetch of the connect;
the connect messages are in `companion-connection`. Each later change SHALL arrive as an event
and update the `now_playing()` receivers. The device may not send an item that was paused before
connect, so the value can be empty while such an item exists.

#### Scenario: Something plays at connect
- **WHEN** the device sends a now playing event in answer to the fetch at connect
- **THEN** `now_playing()` holds that data when `connect` returns

#### Scenario: No answer to the fetch
- **WHEN** the device does not answer the now playing fetch at connect
- **THEN** `connect` succeeds and the value is empty

### Requirement: A late first event is a change
When the value is not known after connect (no answer or an error answer to the fetch, or an
event that could not be read), the first event that can be read SHALL count as a change for
the receivers, also when the value stays the same. Other events SHALL count as a change only
when the value changed.

#### Scenario: Empty first event after a failed fetch
- **WHEN** the fetch at connect got no answer and the first event leaves the value empty
- **THEN** receivers see a change

### Requirement: Position at a system time
`position_at` SHALL follow the rule of the MRP `NowPlaying::position_at` in `mrp-now-playing`: the
value of `position` with the `SystemTime` in MRP time.

#### Scenario: Playing for 5 s
- **WHEN** elapsed is 10 at timestamp 100, the rate is 1.0, the duration is 20 and the time is 105 s after 2001-01-01
- **THEN** `position_at` is 15
