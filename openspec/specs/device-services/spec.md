# device-services Specification

## Purpose

Lets a caller use the Companion services of an Apple TV: power, apps, user accounts and text input,
and read the flags that say what the current app and screen support. Which protocol each call needs,
and the error without it, is in `apple-tv-handle`.

## Requirements

### Requirement: Power state on request
`power_state` SHALL send `FetchAttentionState` and return the state of the answer: 1 is
`Asleep`, 2 `Screensaver`, 3 `Awake`, 4 `Idle`, and any other value `Unknown`.
`AttentionState::is_on` SHALL be true for `Screensaver`, `Awake` and `Idle`.

#### Scenario: Device in the screensaver
- **WHEN** the device answers `FetchAttentionState` with state 2
- **THEN** `power_state` returns `AttentionState::Screensaver`

### Requirement: Last known power state
`last_power_state` SHALL return the last power state without a request. Each `SystemStatus` or
`TVSystemStatus` event SHALL set it, also an unknown state. A fetch answer, from the connect, from
`refresh` or from `power_state`, SHALL set it only while there was no event and no known fetch
answer, and an `Unknown` answer SHALL NOT be stored. It SHALL be `Unknown` while the device has not
said. A wake by `play_pause` sets it to `Awake` for a time, see `playback-control`.

#### Scenario: Event before the fetch answer
- **WHEN** the device sends a `SystemStatus` event with `Awake` before it answers the connect fetch with `Asleep`
- **THEN** `last_power_state` returns `Awake`

#### Scenario: Power state from refresh
- **WHEN** the device answered the connect power fetch with an unknown state and answers the power fetch of `refresh` with state 2
- **THEN** `last_power_state` returns `Screensaver`

### Requirement: Turn off records the start of the sleep
`turn_off` SHALL press the `Sleep` key over Companion. When a Companion `press` or `click` of
`Sleep` works, also one from `turn_off`, and no sleep start is known, the client SHALL store the
time as the sleep start. An `Asleep` event SHALL store it in the same way. An `Awake`,
`Screensaver` or `Idle` event SHALL clear it, and so SHALL a Companion `press` or `click` of
`Wake` that works and was sent 6 s or more after the start, also one from `turn_on`. Other key
calls SHALL NOT change it.

#### Scenario: Sleep from another remote
- **WHEN** no sleep start is known and the device sends an `Asleep` event
- **THEN** the time of the event is the start of the sleep

#### Scenario: Turn off again after a wake
- **WHEN** the caller calls `turn_off`, `turn_on`, and right after its `Wake` press `turn_off` and `turn_on` again
- **THEN** the second `Wake` key is pressed about 6 s after the second `turn_off`

#### Scenario: Turn off while asleep
- **WHEN** the device sent an `Asleep` event 4 s ago and the caller calls `turn_off` and then `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the event

#### Scenario: Sleep key press
- **WHEN** the caller presses `Key::Sleep` over Companion and right after it calls `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the `Sleep` press

#### Scenario: Wake key press after the wait
- **WHEN** the caller calls `turn_off`, presses `Key::Wake` 7 s later, and then calls `turn_off` and `turn_on`
- **THEN** the second `Wake` is pressed about 6 s after the second `turn_off`

#### Scenario: Wake key press too early
- **WHEN** the caller calls `turn_off`, presses `Key::Wake` right after it, and then calls `turn_on`
- **THEN** the `Wake` of `turn_on` is pressed about 6 s after the `turn_off`

#### Scenario: Sleep key click
- **WHEN** the caller calls `click(Key::Sleep)` over Companion and right after it calls `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the `Sleep` click

#### Scenario: Wake key click after the wait
- **WHEN** the caller calls `turn_off`, calls `click(Key::Wake)` over Companion 7 s later, and then calls `turn_off` and `turn_on`
- **THEN** the second `Wake` is pressed about 6 s after the second `turn_off`

#### Scenario: A click that the device refuses
- **WHEN** no sleep start is known, the device answers `click(Key::Sleep)` with an error, and the caller calls `turn_on`
- **THEN** the `Wake` key is pressed at once

### Requirement: Turn on waits until a wake can work
tvOS 27 ignores a wake that comes less than about 5 s after the device starts to sleep. `turn_on`
SHALL therefore wait until 6 s have passed since the known start of the sleep, and then press the
`Wake` key. Without a known sleep start it SHALL press `Wake` at once. A sleep that started before
the connection was made is not known. `Ok` SHALL NOT mean that the device woke. Commands sent after
`turn_on` work, also before `power_state` returns `Awake`, which takes about 5 s.

#### Scenario: Wake right after sleep
- **WHEN** the caller calls `turn_off` and 1 s later `turn_on`
- **THEN** the `Wake` key is pressed about 6 s after the sleep started

### Requirement: Launch an app or open a URL
`launch_app(bundle_id)` SHALL send the request `LaunchApp` with the bundle id in `BundleIDKey`;
what it does when the device has no handler is in "Launch falls back to the legacy request".
The bundle id SHALL be sent as given, also when it is empty. `open_url(url)` SHALL send
`_launchApp` with the URL in `_urlS`; the device opens it in the app that handles it. Both SHALL
wait for the answer of the device.

#### Scenario: Launch by bundle id
- **WHEN** the caller calls `launch_app("com.netflix.Netflix")`
- **THEN** the device gets `LaunchApp` with `BundleIDKey` set to `com.netflix.Netflix`, and no `_launchApp`

#### Scenario: Open a URL
- **WHEN** the caller calls `open_url("https://example.com")`
- **THEN** the device gets `_launchApp` with `_urlS` set to `https://example.com`, and no `LaunchApp`

### Requirement: List installed apps
`apps` SHALL send `FetchLaunchableApplicationsEvent` and return one `App` for each entry of the
answer that has a text key and a text value: the key is the bundle id and the value the name. Other
entries SHALL be skipped. An answer without a content dictionary SHALL fail with a Companion error.
Not all tvOS versions answer this request.

#### Scenario: Entry that is not text
- **WHEN** the answer has two text entries and one entry with a number value
- **THEN** `apps` returns two apps

### Requirement: User accounts
`accounts` SHALL send `FetchUserAccountsEvent` and return one `Account` (id and name) for each text
entry of the answer, as `apps` does. `switch_account(id)` SHALL send `SwitchUserAccountEvent` with
the id in `SwitchAccountID`. On tvOS 26.6.1, `switch_account` switched one time, but switching back
to the first account failed.

#### Scenario: Switch
- **WHEN** the caller calls `switch_account` with an id from `accounts`
- **THEN** the device gets `SwitchUserAccountEvent` with that id

### Requirement: Read the focused text field
The library SHALL keep the state of the focused text field (see "The text state follows the
device") and SHALL answer a read from it, without a request to the device. `text` SHALL return
the whole text of the field: the text before the cursor, followed by the text after the cursor.
It SHALL return `None` when no text field has focus. A read is a text call: "A text call needs a
started text session" and "A payload that cannot be read" say when it waits or fails.

#### Scenario: No text field
- **WHEN** no text field has focus and the caller calls `text`
- **THEN** the call returns `Ok(None)`

#### Scenario: Cursor in the middle
- **WHEN** the device reports a field with `contextBeforeInput` "ab" and `contextAfterInput` "cd", and the caller calls `text`
- **THEN** the call returns `Ok(Some("abcd"))`

#### Scenario: Two reads
- **WHEN** the text session is started, a text field has focus, and the caller calls `text` two times
- **THEN** both calls return the text, and the device gets no message for them

### Requirement: Change the focused text field
`set_text` SHALL replace the text, `append_text` SHALL insert text at the cursor and `clear_text`
SHALL remove all text, each with at most one `_tiC` event. Each SHALL fail with
`Error::NoTextField` when no text field has focus, and SHALL then send no `_tiC`. A call with
nothing to change SHALL send nothing and return `Ok`. Text calls can run at the same time; see
"Text changes at the same time".

#### Scenario: No text field
- **WHEN** no text field has focus and the caller calls `set_text("abc")`
- **THEN** the call fails with `Error::NoTextField` and no `_tiC` event is sent

#### Scenario: Append empty text
- **WHEN** a text field has focus and the caller calls `append_text("")`
- **THEN** the call returns `Ok` and no `_tiC` event is sent

#### Scenario: Empty text without a text field
- **WHEN** no text field has focus and the caller calls `append_text("")`
- **THEN** the call fails with `Error::NoTextField`

#### Scenario: Clear an empty field
- **WHEN** a text field with no text has focus and the caller calls `clear_text`
- **THEN** the call returns `Ok` and no `_tiC` event is sent

### Requirement: A failed set_text keeps the old text
`set_text` SHALL send one `_tiC` event that removes the old text and inserts the new text. When
the event cannot be queued, for example with text that is too large (`Error::is_too_large`) or
with a full outbox (`Error::QueueFull`), the call SHALL fail, nothing SHALL be sent, and the text
of the device and the kept state SHALL stay as they were.

#### Scenario: Text too large
- **WHEN** the caller calls `set_text` with text larger than the largest Companion message
- **THEN** the call fails with an error where `is_too_large` is true and the field keeps its text

#### Scenario: Replace
- **WHEN** the field holds "abc" and the caller calls `set_text("de")`
- **THEN** the device gets one `_tiC` event whose keyboard output has `deletionCount` 3 and `insertionText` "de"

#### Scenario: Full outbox
- **WHEN** the field holds "abc", the outbox is full and the caller calls `set_text("de")`
- **THEN** the call fails with `Error::QueueFull`, and `text` still returns `Ok(Some("abc"))`

### Requirement: Media control flags
`media_controls` SHALL return the last flags of the device: `MediaControlFlags` of the
`FetchMediaControlStatus` answer or of a `MediaControlStatus` event, or `_mcF` of `_iMC` in the
legacy form (see `playback-control`). It SHALL be `None` until the device sent flags. The flags
are not zero while a player is in front, also when paused. With a paused app in the background
and the Home Screen in front, they can be 0 or not. So a value that is not zero does not mean
that a player is in front.

#### Scenario: Flags event
- **WHEN** the connection uses the legacy form and the device sends `_iMC` with `_mcF` 0x0003
- **THEN** `media_controls` has `PLAY` and `PAUSE` set

#### Scenario: Flags of the status event
- **WHEN** the connection uses the status form and the device sends `MediaControlStatus` with `MediaControlFlags` 0x0103
- **THEN** `media_controls` has `PLAY`, `PAUSE` and `VOLUME` set, and the receivers of `events()` get one `Event::MediaControl`

#### Scenario: A status event without flags
- **WHEN** the connection uses the status form and the device sends `MediaControlStatus` without `MediaControlFlags`
- **THEN** `media_controls` returns flags 0, as for an `_iMC` event without `_mcF`

#### Scenario: After the close
- **WHEN** `media_controls` has `PLAY` set and the connection is closed
- **THEN** `companion::Client::media_controls` still has `PLAY` set

### Requirement: Media control flag values
`MediaControlFlags` SHALL have the constants `PLAY` 0x0001, `PAUSE` 0x0002, `NEXT_TRACK` 0x0004,
`PREVIOUS_TRACK` 0x0008, `FAST_FORWARD` 0x0010, `REWIND` 0x0020, `VOLUME` 0x0100,
`SKIP_FORWARD` 0x0200 and `SKIP_BACKWARD` 0x0400, each of type `MediaControlFlags`. `contains`
SHALL take a `MediaControlFlags` and be true when all its bits are set, and `is_empty` when no bit
is set.

#### Scenario: Two bits
- **WHEN** the flags are 0x0003
- **THEN** `contains(MediaControlFlags::PLAY | MediaControlFlags::PAUSE)` is true and `is_empty()` is false

### Requirement: Siri setting
`siri_enabled` SHALL be read at connect from the answer to `FetchSiriStatus` when that answer
holds Siri information that can be read, else from the system info answer. It SHALL be updated
with each `SiriStatus` event, which the device also sends when the user account changed; an event
that comes before the connect answers has priority over them. It SHALL be `None` when the device
does not say.

#### Scenario: Siri turned off
- **WHEN** the device sends a `SiriStatus` event that says Siri is off
- **THEN** `siri_enabled` returns `Some(false)`

#### Scenario: The fetch and the system info differ
- **WHEN** the system info answer says Siri is on and the `FetchSiriStatus` answer says Siri is off
- **THEN** `siri_enabled` returns `Some(false)`

#### Scenario: The fetch is refused
- **WHEN** the device answers `FetchSiriStatus` with an error and the system info answer says Siri is on
- **THEN** `siri_enabled` returns `Some(true)`

### Requirement: Guide support of the current screen
`guide_supported` SHALL be true when the Guide button does something on the current screen, from the
`SupportedActions` answer at connect and from each `ScreenChanged` event. It SHALL be `None` while
the device has not said. The `ScreenChanged` event that answers the connect fetch SHALL NOT be sent
to `events()`. When the connect fetch got no answer, the first such event SHALL be sent.

#### Scenario: Connect fetch answered
- **WHEN** the device answers the connect fetch with a `SupportedActions` event with `GuideSupportedKey` true
- **THEN** `guide_supported` returns `Some(true)` and `events()` gets no `ScreenChanged` for it

### Requirement: What a screen change tells
`Event::ScreenChanged` SHALL come only when the device sends it, and the device does not send it
for a pause or for moves in menus. The event names no app, so it SHALL NOT be used to find the app
in front.

#### Scenario: A pause
- **WHEN** the user pauses a video
- **THEN** no `ScreenChanged` event comes for the pause

### Requirement: Flags keep their last value
`last_power_state`, `media_controls`, `siri_enabled` and `guide_supported` of `companion::Client`
SHALL keep their last value after the connection closes. They are what the device reports. What
`AppleTv` returns for them without an open Companion connection is in `apple-tv-handle`.

#### Scenario: After a close
- **WHEN** the Companion connection closes after the device sent `Awake`
- **THEN** `companion::Client::last_power_state` still returns `Awake`

### Requirement: Turn on fails at once on a closed connection
`turn_on` SHALL fail with `Error::Closed` at once when the Companion connection is closed, without
the wait after a sleep.

#### Scenario: Closed right after sleep
- **WHEN** the caller calls `turn_off`, closes the connection and calls `turn_on`
- **THEN** `turn_on` fails with `Error::Closed` without a wait

### Requirement: The text field comes from the _tiStart answer
The library SHALL read the focused text field from the keyed archive in `_tiD` of the `_tiStart`
answer and of each `_tiStarted` and `_tiC` event: the session UUID, `contextBeforeInput` and
`contextAfterInput` of the document state, `prompt` and `title` of the document traits, and the
secure flag of the input traits. A text that is not set or `$null` SHALL be empty. The title
SHALL be `prompt`, else `title`, else `None`. The secure flag SHALL be `None` when the payload
does not say.

#### Scenario: A field with no text
- **WHEN** the `_tiStart` answer has a `_tiD` archive whose `contextBeforeInput` is `$null`
- **THEN** `text` returns `Ok(Some(""))`

#### Scenario: Data that is not a plist
- **WHEN** the `_tiStart` answer has a `_tiD` that is not a binary plist
- **THEN** the text call fails with `Error::Companion(InvalidField("_tiD"))`

#### Scenario: Prompt and title
- **WHEN** the document traits of the payload have `prompt` "Search" and `title` "Movies"
- **THEN** the `title` of the field that `text_field` returns is "Search"

#### Scenario: A started event with a field
- **WHEN** no field had focus at connect and the device sends `_tiStarted` with a field that holds "abc"
- **THEN** `text` returns `Ok(Some("abc"))`

### Requirement: Media control flags join with |
`|` on two `MediaControlFlags` SHALL give the flags with the bits of both.

#### Scenario: Play and volume
- **WHEN** a caller joins `MediaControlFlags::PLAY | MediaControlFlags::VOLUME`
- **THEN** the result is `MediaControlFlags(0x0101)`

### Requirement: One text session per connection
The `_tiStart` of the connect SHALL start the text session of the connection. A text call SHALL
NOT send `_tiStop`. After a `_tiStart` of the connection was answered in time without an error,
no text call SHALL send `_tiStart`. An answer to a `_tiStart` that comes after the time limit
of that `_tiStart` SHALL be dropped, as any response that no request waits for.

#### Scenario: Many text calls
- **WHEN** the device answered the `_tiStart` of the connect, and the caller calls `text`, `set_text`, `append_text` and `delete_text` on the connection
- **THEN** the device has got one `_tiStart`, from the connect, and gets no `_tiStop` before the close

#### Scenario: A late answer
- **WHEN** a `text` call sent `_tiStart` and failed with `Error::NoAnswer`, the device then answers that `_tiStart`, and the caller calls `text` again
- **THEN** the second call sends `_tiStart` again and returns the field of the new answer

### Requirement: A text call needs a started text session
While no `_tiStart` was answered in time without an error, each text call (a read or a write)
SHALL wait for the `_tiStart` that waits for its answer, or SHALL send `_tiStart` when none
waits. A `_tiStart` of a text call waits at most the request time limit from the time it was
queued. When it gets an error answer, each call that waits SHALL fail with that error. When it
gets no answer in time, each SHALL fail with `Error::NoAnswer`. The next text call SHALL then
send `_tiStart` again.

#### Scenario: The start of the connect got no answer
- **WHEN** the device did not answer the `_tiStart` of the connect before `connect` returned, a field that holds "abc" has focus, and the caller calls `text` two times, one after the other
- **THEN** the first call sends `_tiStart` and returns `Ok(Some("abc"))` from its answer, and the second call sends no request

#### Scenario: Two text calls at the same time
- **WHEN** no `_tiStart` was answered, none waits, a field that holds "abc" has focus, and the caller calls `text` and `text_field` at the same time
- **THEN** the device gets one `_tiStart`, and both calls return the field of its answer

#### Scenario: The shared start fails
- **WHEN** two text calls wait for one `_tiStart` and the device answers it with an error
- **THEN** both calls fail with the error of the device, no `_tiC` is sent, and the next text call sends `_tiStart` again

#### Scenario: A call that stops waiting
- **WHEN** a text call sent `_tiStart`, its future is dropped, and the device then answers within the time limit with a field that holds "abc"
- **THEN** the next `text` call sends no request and returns `Ok(Some("abc"))`

### Requirement: A text session start that is not sent
A `_tiStart` of a text call that cannot be queued SHALL fail only that call, with the error of
the queue. A `_tiStart` that is still in the outbox at its time limit SHALL be removed by a call
that waits for it, else by the next text call; each call that waits SHALL fail with
`Error::SendTimeout`. When the connection closes during the wait, each call that waits SHALL
fail with `Error::Disconnected`. A text call on a closed connection SHALL fail with
`Error::Closed`.

#### Scenario: The device does not read
- **WHEN** no `_tiStart` was answered, the device does not read, and the caller calls `text`
- **THEN** the call fails with `Error::SendTimeout` after the request time limit, and the device gets no `_tiStart` from this call when it reads again

#### Scenario: Close during the wait
- **WHEN** a text call waits for the answer to `_tiStart` and the connection closes
- **THEN** the call fails with `Error::Disconnected`

#### Scenario: A full outbox
- **WHEN** no `_tiStart` was answered, none waits, the outbox is full, and the caller calls `text`
- **THEN** the call fails with `Error::QueueFull`, and the next text call sends `_tiStart`

### Requirement: The text state follows the device
The kept state SHALL be one of: no field, one field, not readable. A `_tiStarted` event, and a
`_tiStart` answer that comes in time without an error, SHALL set it from their payload alone, or
to "no field" without a `_tiD`. A `_tiStopped` event SHALL set "no field". A `_tiC` event
SHALL change it only with a `_tiD`; see "A text change replaces the parts of its payload". A
payload of the device SHALL win over a change that a text call made.

#### Scenario: The user types on the device
- **WHEN** the field holds "abc" and the device sends a `_tiC` event whose document state has `contextBeforeInput` "abcd"
- **THEN** `text` returns `Ok(Some("abcd"))`

#### Scenario: The field loses focus
- **WHEN** the device sends `_tiStopped`
- **THEN** `text` returns `Ok(None)`, and `set_text` fails with `Error::NoTextField` and sends no `_tiStart`

#### Scenario: A started event without data
- **WHEN** a field that holds "abc" has focus and the device sends a `_tiStarted` event without `_tiD`
- **THEN** `text` returns `Ok(None)`

#### Scenario: A change event without data
- **WHEN** a field that holds "abc" has focus and the device sends a `_tiC` event without `_tiD`
- **THEN** `text` returns `Ok(Some("abc"))`

#### Scenario: A new field replaces the old one
- **WHEN** a field with the title "Search" that holds "abc" has focus and the device sends a `_tiStarted` event whose payload has a session UUID and no other part
- **THEN** `text_field` returns a field with no text and no title

### Requirement: A text change replaces the parts of its payload
A `_tiC` payload SHALL replace both texts when it has a document state, the title and the secure
flag when it has document traits, and the session UUID when it has one. The other parts of the
kept field SHALL stay. While no field is kept (the state is "no field" or "not readable"), a
`_tiC` payload with a session UUID SHALL set the field from the payload alone, and a `_tiC`
payload without one SHALL change nothing.

#### Scenario: A change with only the document state
- **WHEN** a field with the title "Search" that holds "abc" has focus, the device sends a `_tiC` event whose payload has `contextBeforeInput` "abcd" and no session UUID, and the caller calls `append_text("e")`
- **THEN** `text_field` returned the text "abcd" and the title "Search" before the call, and the `_tiC` of the call has the session UUID of the field

#### Scenario: A document state without the text after the cursor
- **WHEN** the kept field has the text "cd" after the cursor and the device sends a `_tiC` event whose document state has only `contextBeforeInput` "ab"
- **THEN** `text` returns `Ok(Some("ab"))`

#### Scenario: A change without a session UUID and without a kept field
- **WHEN** no field is kept and the device sends a `_tiC` event whose payload has a document state and no session UUID
- **THEN** `text` returns `Ok(None)`

#### Scenario: A change with a session UUID and without a kept field
- **WHEN** no field is kept and the device sends a `_tiC` event whose payload has a session UUID and `contextBeforeInput` "abc"
- **THEN** `text` returns `Ok(Some("abc"))`

### Requirement: A payload that cannot be read
A `_tiD` with a `_tiV` that is an integer other than 1 SHALL NOT be read, whatever it holds: a
`_tiC` event SHALL then change nothing, and a `_tiStart` answer or a `_tiStarted` event SHALL
set "no field". Else a `_tiD` that is not a binary plist SHALL set the state to "not readable",
and so SHALL a `_tiStart` answer or a `_tiStarted` event without a session UUID of 16 bytes.
While the state is "not readable", each text call SHALL fail with
`Error::Companion(InvalidField)` and send nothing.

#### Scenario: A change that is not a plist
- **WHEN** a field has focus and the device sends a `_tiC` event with a `_tiD` that is not a binary plist
- **THEN** `text` and `set_text` fail with `Error::Companion(InvalidField("_tiD"))`, and no `_tiC` is sent

#### Scenario: A readable payload after one that was not
- **WHEN** a `_tiStarted` event has a `_tiD` that is not a binary plist, and a later `_tiStarted` event has a field that holds "abc"
- **THEN** `text` fails after the first event and returns `Ok(Some("abc"))` after the second

#### Scenario: A started event without a session UUID
- **WHEN** the device sends a `_tiStarted` event whose payload is a keyed archive without a session UUID
- **THEN** `text` fails with `Error::Companion(InvalidField("sessionUUID"))`

#### Scenario: A change with another version
- **WHEN** a field that holds "abc" has focus and the device sends a `_tiC` event with `_tiV` 2 and a `_tiD` that is not a binary plist
- **THEN** `text` returns `Ok(Some("abc"))`

#### Scenario: A new field with another version
- **WHEN** a field that holds "abc" has focus and the device sends a `_tiStarted` event with a `_tiD` and `_tiV` 2
- **THEN** `text` returns `Ok(None)`

#### Scenario: A session UUID of another size
- **WHEN** the `_tiStart` answer has a payload whose session UUID has 15 bytes
- **THEN** `text` fails with `Error::Companion(InvalidField("sessionUUID"))`

#### Scenario: A payload without a version
- **WHEN** the `_tiStart` answer has a `_tiD` with a field that holds "abc" and no `_tiV`
- **THEN** `text` returns `Ok(Some("abc"))`

### Requirement: A text change of the device gives an event
The library SHALL give `Event::TextInputChanged` to the receivers of `events()` for each `_tiC`
event of the device that has a `_tiD`, whatever the payload did to the kept state. A `_tiC` event
without a `_tiD` SHALL give no event. It SHALL give `Event::TextInputStarted` for each
`_tiStarted` event and `Event::TextInputStopped` for each `_tiStopped` event. Each event SHALL be
given after the state was set. A `_tiStart` answer and a text call of the library SHALL give no
event.

#### Scenario: A change with the same text
- **WHEN** a field that holds "abc" has focus and the device sends a `_tiC` event whose payload holds "abc"
- **THEN** the receivers of `events()` get one `Event::TextInputChanged`

#### Scenario: A change with another version
- **WHEN** a field that holds "abc" has focus and the device sends a `_tiC` event with a `_tiD` and `_tiV` 2
- **THEN** the receivers of `events()` get `Event::TextInputChanged`, and `text` returns `Ok(Some("abc"))`

#### Scenario: A change event without data
- **WHEN** the device sends a `_tiC` event without `_tiD`
- **THEN** the receivers of `events()` get no event for it

#### Scenario: A change by the library
- **WHEN** a field has focus and the caller calls `append_text("d")`
- **THEN** the receivers of `events()` get no `Event::TextInputChanged` for the call

#### Scenario: A read after the event
- **WHEN** a receiver gets `Event::TextInputStarted` for a field that holds "abc" and then calls `text`
- **THEN** the call returns `Ok(Some("abc"))`

### Requirement: Text operations carry the fields of the iPhone remote
Each `_tiC` event of the library SHALL have `_tiV` 1 and an archived `RTITextOperations` with
`keyboardOutput`, `targetSessionUUID`, `isExplicitAutoFillInvocation` false,
`isAutoFillTextOperation` false and `sourceRevision`; see "The source revision has the form of
the iPhone". The keyboard output SHALL have `deletionCount` when the count is not 0 and
`insertionText` when the text is not empty.
`textToAssert` and `inputSourceState` SHALL NOT be sent.

#### Scenario: Clear
- **WHEN** the field holds "hello" and the caller calls `clear_text`
- **THEN** the device gets one `_tiC` whose keyboard output has `deletionCount` 5 and no `insertionText`, and whose operations have no `textToAssert`

#### Scenario: Append
- **WHEN** the field holds "abc" and the caller calls `append_text("d")`
- **THEN** the device gets one `_tiC` whose keyboard output has `insertionText` "d" and no `deletionCount`

### Requirement: The source revision has the form of the iPhone
`sourceRevision` SHALL be a 64-bit integer. Its high 32 bits SHALL be a random value that is not
0 and that stays the same for the whole process. Its low 32 bits SHALL be a counter of the
process: each `_tiC` event of the library takes the next value, and the first value is 1. A
text call that has nothing to send (no count and no text) SHALL take no value. A call whose
event cannot be queued may take one.

#### Scenario: The revision counts up
- **WHEN** the caller sends two text changes, a call between them has nothing to send (`append_text("")`), and no other text change is made in the process in that time
- **THEN** the high 32 bits of both `sourceRevision` values are equal and not 0, and the low 32 bits of the second are one more than those of the first

#### Scenario: Two connections
- **WHEN** two connections of one process each send a text change
- **THEN** both `sourceRevision` values have the same high 32 bits, and their low 32 bits differ

### Requirement: The delete count of set_text and clear_text covers the whole field
`set_text` and `clear_text` SHALL send a `deletionCount` that is the length of the kept text before
and after the cursor together, in UTF-16 code units, as the iPhone remote sends the length of the
text of the device. The device counts `deletionCount` in grapheme clusters, or in UTF-16 code
units in some fields, and deletes all text before the cursor for a count above its length, so
this count is never too small for the kept text.

#### Scenario: Clear with the cursor in the middle
- **WHEN** the device reports a field with `contextBeforeInput` "ab" and `contextAfterInput` "cd", and the caller calls `clear_text`
- **THEN** the device gets one `_tiC` with `deletionCount` 4

#### Scenario: A character of two code units
- **WHEN** the field holds one emoji of two UTF-16 code units and the caller calls `clear_text`
- **THEN** the device gets one `_tiC` with `deletionCount` 2

### Requirement: Delete characters before the cursor
`delete_text(count)` SHALL send one `_tiC` with `deletionCount` `count`, then remove the last
`count` characters of the kept text before the cursor, or all when there are fewer. A character
is one extended grapheme cluster (Unicode UAX #29), as most fields of the device count it. The
text after the cursor SHALL stay. A count of 0, or no text before the cursor, SHALL send nothing
and return `Ok`. Without a focused text field the call SHALL fail with `Error::NoTextField`.

#### Scenario: Delete one character
- **WHEN** the field holds "abc" and the caller calls `delete_text(1)`
- **THEN** the device gets one `_tiC` with `deletionCount` 1 and no `insertionText`, and `text` then returns `Ok(Some("ab"))`

#### Scenario: A character of two code units
- **WHEN** the field holds "a" and then one emoji of two UTF-16 code units, and the caller calls `delete_text(1)`
- **THEN** the device gets one `_tiC` with `deletionCount` 1, and `text` then returns `Ok(Some("a"))`

#### Scenario: A character of two scalar values
- **WHEN** the field holds "a", "e" and U+0301, and the caller calls `delete_text(1)`
- **THEN** the device gets one `_tiC` with `deletionCount` 1, and `text` then returns `Ok(Some("a"))`

#### Scenario: A count above the length
- **WHEN** the device reports a field with `contextBeforeInput` "abc" and `contextAfterInput` "de", and the caller calls `delete_text(10)`
- **THEN** the device gets one `_tiC` with `deletionCount` 10, and `text` then returns `Ok(Some("de"))`

#### Scenario: No text before the cursor
- **WHEN** the device reports a field with `contextBeforeInput` "" and `contextAfterInput` "cd", and the caller calls `delete_text(1)`
- **THEN** the call returns `Ok` and no `_tiC` event is sent

#### Scenario: No text field
- **WHEN** no text field has focus and the caller calls `delete_text(0)`
- **THEN** the call fails with `Error::NoTextField`

### Requirement: A text call changes the kept state at once
When a text call has queued its `_tiC`, the library SHALL apply the same change to the kept state
before the call returns. `append_text` SHALL add its text to the text before the cursor.
`delete_text` SHALL remove the deleted characters from the end of the text before the cursor.
`set_text` SHALL leave the new text before the cursor and no text after it. `clear_text` SHALL
leave no text. A call that fails SHALL NOT change the state.

#### Scenario: Two changes in a row
- **WHEN** the field holds "abc" and the caller calls `append_text("d")` and then `set_text("x")` before the device sends an event
- **THEN** the `_tiC` of `set_text` has `deletionCount` 4

#### Scenario: Clear with the cursor in the middle
- **WHEN** the device reports a field with `contextBeforeInput` "ab" and `contextAfterInput` "cd", and the caller calls `clear_text`
- **THEN** `text_field` then returns a field with no text before and after the cursor

#### Scenario: The device answers a change
- **WHEN** the field holds "abc", the caller calls `append_text("d")`, and the device then sends a `_tiC` event whose document state has `contextBeforeInput` "abcD"
- **THEN** `text` returns `Ok(Some("abcD"))`

### Requirement: Text changes at the same time
The device does not answer a `_tiC` event, so `Ok` of a text change SHALL mean that the event
was queued. When text calls run at the same time, each SHALL read the kept state, queue its
event and change the kept state as one step, so the events SHALL be sent in the order in which
the calls changed the kept state.

#### Scenario: Two changes at the same time
- **WHEN** the field holds "abc" and two tasks call `append_text("d")` and `clear_text` at the same time
- **THEN** the device gets two `_tiC` events, and the `deletionCount` of the clear is 4 when the insert was sent first and 3 when the clear was sent first

### Requirement: The kept text is bounded
The kept text before and after the cursor together SHALL be at most as large as the largest
Companion message that the library can send (`ratv_companion::MAX_MESSAGE_LEN`), in bytes of
UTF-8. An `append_text` that would make the kept text larger SHALL fail with an error where
`Error::is_too_large` is true, SHALL send nothing and SHALL NOT change the state.

#### Scenario: An append that passes the bound
- **WHEN** the kept text and the text of an `append_text` call are together larger than the largest Companion message, and the text of the call alone fits into one message
- **THEN** the call fails with an error where `is_too_large` is true, no `_tiC` is sent, and `text` returns the same text as before

### Requirement: The text state is dropped at close
When the connection closes, the library SHALL drop the kept text state. Each text call of
`companion::Client`, also `text` and `text_field`, SHALL then fail with `Error::Closed`. The
flags of the connection keep their last value after a close; the text SHALL NOT be kept, because
it can hold a password.

#### Scenario: Read after a close
- **WHEN** a field that holds "abc" has focus, the connection closes, and the caller calls `companion::Client::text` and `text_field`
- **THEN** both calls fail with `Error::Closed`

### Requirement: text_field gives the whole field
`text_field` SHALL return the kept state as a `TextField`, without a request: the public fields
`text_before` and `text_after` (the text on each side of the cursor), `title`, and `secure`. It
SHALL return `None` when no text field has focus, and SHALL wait and fail as `text` does.
`TextField` SHALL be `#[non_exhaustive]`, so a new field is not a breaking change. What `Debug`
of a `TextField` shows is in `logging-and-privacy`.

#### Scenario: Cursor in the middle
- **WHEN** the device reports a field with `contextBeforeInput` "ab" and `contextAfterInput` "cd"
- **THEN** `text_field` returns a field with `text_before` "ab" and `text_after` "cd"

#### Scenario: No text field
- **WHEN** no text field has focus and the caller calls `text_field`
- **THEN** the call returns `Ok(None)`

#### Scenario: A struct literal outside the crate
- **WHEN** code outside the crate builds a `TextField` with a struct literal
- **THEN** the code does not compile

### Requirement: Only the media control form in use gives flags
In the status form of media control, an `_iMC` event SHALL change no flags and SHALL give no
`Event::MediaControl`. In the legacy form, the same SHALL hold for a `MediaControlStatus` event.
So one change of the flags on the device gives one `Event::MediaControl`, also when the device
sends both events for it. The forms are in `playback-control`.

#### Scenario: Both events in the status form
- **WHEN** the connection uses the status form and the device sends `_iMC` with `_mcF` 0x0003 and then `MediaControlStatus` with `MediaControlFlags` 0x0103
- **THEN** `media_controls` has `PLAY`, `PAUSE` and `VOLUME` set, and the receivers of `events()` get one `Event::MediaControl`

#### Scenario: Both events in the legacy form
- **WHEN** the connection uses the legacy form and the device sends `MediaControlStatus` with `MediaControlFlags` 0x0103 and then `_iMC` with `_mcF` 0x0003
- **THEN** `media_controls` has `PLAY` and `PAUSE` set and `VOLUME` not set, and the receivers of `events()` get one `Event::MediaControl`

### Requirement: A fetch answer with flags counts as a flags event
An answer in time to `FetchMediaControlStatus` that has no error and has `MediaControlFlags`,
at connect and in `refresh`, SHALL set the flags and give one `Event::MediaControl` to the receivers of `events()`, as a
flags event does, also when the flags did not change. An answer without an error and without
`MediaControlFlags` SHALL change no flags and give no event. The answer to the fetch of
`refresh` SHALL be read as long as no newer flags fetch replaced it.

#### Scenario: The answer of a refresh
- **WHEN** the connection uses the status form, `media_controls` has `PLAY` set, and the device answers the `FetchMediaControlStatus` of `refresh` with `MediaControlFlags` 0x0001
- **THEN** `media_controls` still has `PLAY` set, and the receivers of `events()` get one `Event::MediaControl`

#### Scenario: An answer without flags
- **WHEN** the device answers `FetchMediaControlStatus` at connect without an error and without `MediaControlFlags`
- **THEN** `media_controls` returns `None`, no `Event::MediaControl` is sent, and the connection uses the status form

#### Scenario: An error answer in a refresh
- **WHEN** the connection uses the status form, `media_controls` has `PLAY` set, and the device answers the `FetchMediaControlStatus` of `refresh` with an error
- **THEN** `media_controls` still has `PLAY` set, no `Event::MediaControl` is sent, and the connection still uses the status form

### Requirement: Flags events before the media control form is set are ignored
Until the media control form of a connection is set, a `MediaControlStatus` event and an `_iMC`
event SHALL change no flags and SHALL give no `Event::MediaControl`. The form is set by the
answer to the `FetchMediaControlStatus` of the connect, or at the connect step limit; see
`playback-control`. The fetch answer, or the `_iMC` event that follows the legacy registration,
gives the present flags.

#### Scenario: A status event before the fetch answer
- **WHEN** the device sends `MediaControlStatus` with `MediaControlFlags` 0x0003 and then answers the `FetchMediaControlStatus` of the connect without an error and without `MediaControlFlags`
- **THEN** `media_controls` returns `None` when `connect` returns

#### Scenario: A legacy event before the fetch answer
- **WHEN** the device sends `_iMC` with `_mcF` 0x0003 and then answers the `FetchMediaControlStatus` of the connect with `MediaControlFlags` 0x0103
- **THEN** `media_controls` has `PLAY`, `PAUSE` and `VOLUME` set when `connect` returns

#### Scenario: A status event right after the fetch answer
- **WHEN** the device answers the `FetchMediaControlStatus` of the connect with `MediaControlFlags` 0x0003, sends `MediaControlStatus` with `MediaControlFlags` 0x0103 right after it, and answers the other start requests after that
- **THEN** `media_controls` has `PLAY`, `PAUSE` and `VOLUME` set when `connect` returns

### Requirement: The protocol crate reads the flags of both forms
In `ratv-companion`, `Event::parse` SHALL read a `MediaControlStatus` event as
`Event::MediaControl` with the flags of `MediaControlFlags`, as it reads `_iMC` with `_mcF`; a
missing flags key SHALL give flags 0 in both. `media_control_status` SHALL return the flags of
`MediaControlFlags` in the content of a message, an event or an answer, and `None` when the key
is missing or is not a number. The protocol crate SHALL NOT choose between the forms.

#### Scenario: A status event
- **WHEN** a caller parses a `MediaControlStatus` event with `MediaControlFlags` 0x0103
- **THEN** `Event::parse` returns `Event::MediaControl` with `PLAY`, `PAUSE` and `VOLUME` set

#### Scenario: An answer without flags
- **WHEN** a caller reads an answer with empty content with `media_control_status`
- **THEN** the result is `None`

### Requirement: A launch of an unknown app gives no error
`launch_app` SHALL return `Ok` when the device answers `LaunchApp` without an error. A device
with tvOS 27.3 answers so also for a bundle id of no installed app, and then opens nothing. So
`Ok` SHALL mean only that the device took the request, not that an app opened.

#### Scenario: A bundle id of no installed app
- **WHEN** the caller calls `launch_app` with a bundle id that the device does not have, and the device answers `LaunchApp` with an empty dictionary
- **THEN** `launch_app` returns `Ok`

### Requirement: Launch falls back to the legacy request
When the device answers `LaunchApp` with the missing handler error (`_ec` 58822), `launch_app`
SHALL send `_launchApp` with the bundle id in `_bundleID` and return the result of that request,
and later `launch_app` calls on the connection SHALL send only `_launchApp`. When `LaunchApp`
fails in any other way, `launch_app` SHALL fail with that error and SHALL NOT send `_launchApp`.

#### Scenario: A device that does not know LaunchApp
- **WHEN** the device answers `LaunchApp` with `_ec` 58822 and the caller calls `launch_app` two times
- **THEN** the device gets `LaunchApp` and `_launchApp` for the first call and only `_launchApp` for the second, and both calls return `Ok`

#### Scenario: The legacy request is refused
- **WHEN** the device answers `LaunchApp` with `_ec` 58822 and `_launchApp` with `_ec` 4 and `_ed` "FBSOpenApplicationServiceErrorDomain", as tvOS 27.3 answers an unknown app
- **THEN** `launch_app` fails with a device error with code 4 and the domain "FBSOpenApplicationServiceErrorDomain"

#### Scenario: Another error to LaunchApp
- **WHEN** the device answers `LaunchApp` with `_ec` -6727 and the caller calls `launch_app` two times
- **THEN** both calls fail with a device error with code -6727, and the device gets `LaunchApp` two times and no `_launchApp`

#### Scenario: No answer to LaunchApp
- **WHEN** the device does not answer `LaunchApp`
- **THEN** the call fails with `Error::NoAnswer` and no `_launchApp` is sent

### Requirement: Read one app with its details
`app_details(index)` SHALL send one `FetchLaunchableApplicationsEvent` request with
`IncludeAppMetadataKey` true, `AppRangeStartingIndexKey` set to the index as decimal text,
`AppRangeCountKey` "1" and `UsePNG` true. It SHALL return an `AppDetails` with the app of the
one entry of `AppInfos` (the key of the entry is the bundle id, `LocalizedAppName` is the name)
and with `total`, the number in `AppCountKey`. It SHALL send no other request, also when the
request fails.

#### Scenario: The first app
- **WHEN** the caller calls `app_details(0)` and the device answers with one entry `com.example.app` with `LocalizedAppName` "Example", and `AppCountKey` 27
- **THEN** the device got `AppRangeStartingIndexKey` "0" and `AppRangeCountKey` "1", and the result has the app `com.example.app` with the name "Example" and `total` 27

#### Scenario: The largest index
- **WHEN** the caller calls `app_details(4294967295)`
- **THEN** the device gets `AppRangeStartingIndexKey` "4294967295"

#### Scenario: The device refuses the request
- **WHEN** the device answers the request with an error
- **THEN** `app_details` fails with that device error, and the device got one request

### Requirement: An index past the end gives no app
When `AppInfos` of the answer is empty, `app_details` SHALL return an `AppDetails` with `app`
`None` and with the `total` of the answer. This is not an error: a device with tvOS 27.3
answers so for the index that equals its number of apps and for a start index far above it.

#### Scenario: Index past the end
- **WHEN** the device has 27 apps and the caller calls `app_details(27)`
- **THEN** the result has `app` `None` and `total` 27

### Requirement: An app carries its image, type and genre
The `App` of `app_details` SHALL have `image` with the bytes of `ImageKey` as the device sent
them, `app_type` with the number of `ApplicationTypeKey` and `genre` with the number of
`ApplicationGenreKey`. A field SHALL be `None` when the entry lacks its key, when the value has
another type, or when the image has no bytes. The library SHALL NOT check or convert the image.
Each `App` of `apps` SHALL have `None` in all three. `App` SHALL be non-exhaustive.

#### Scenario: An entry with all fields
- **WHEN** the entry has an `ImageKey` of 5000 bytes, `ApplicationTypeKey` 2 and `ApplicationGenreKey` 17
- **THEN** the app has an `image` of these 5000 bytes, `app_type` `Some(2)` and `genre` `Some(17)`

#### Scenario: An entry with only a name
- **WHEN** the entry has `LocalizedAppName` and no other key
- **THEN** the app has `None` in `image`, `app_type` and `genre`

#### Scenario: An image without bytes
- **WHEN** the entry has an `ImageKey` with no bytes
- **THEN** the app has `image` `None`

#### Scenario: An app from apps
- **WHEN** the caller calls `apps`
- **THEN** each `App` has `None` in `image`, `app_type` and `genre`

### Requirement: An app answer that cannot be read fails the call
`app_details` SHALL fail with a Companion error for a missing or wrong field when the answer
has no content dictionary, when `AppInfos` is missing or is not a dictionary, when `AppInfos`
has more than one entry, when the key of the entry is not text, when the entry is not a
dictionary or has no text in `LocalizedAppName`, or when `AppCountKey` is missing or is not an
integer from 0 to 4 294 967 295. The connection SHALL stay open.

#### Scenario: An answer in the form of apps
- **WHEN** the device answers with a dictionary of bundle id to name and no `AppInfos`
- **THEN** `app_details` fails with a Companion error that names `AppInfos`, and a later request on the connection works

#### Scenario: Two entries
- **WHEN** the device answers with two entries in `AppInfos`
- **THEN** `app_details` fails with a Companion error that names `AppInfos`

#### Scenario: An entry without a name
- **WHEN** the one entry has no `LocalizedAppName`
- **THEN** `app_details` fails with a Companion error that names `LocalizedAppName`

#### Scenario: A negative count
- **WHEN** the answer has `AppCountKey` -1
- **THEN** `app_details` fails with a Companion error that names `AppCountKey`

### Requirement: An app answer above the frame limit closes the connection
An answer to `app_details` that is larger than the largest Companion frame that the library
accepts (1 MiB) SHALL close the connection, as any frame above that limit. `app_details` SHALL
then fail with `Error::Disconnected`, and `closed` SHALL give the frame too large error.

#### Scenario: An image of 2 MiB
- **WHEN** the device answers `app_details(0)` with an image of 2 MiB
- **THEN** `app_details` fails with `Error::Disconnected`, and `closed` gives an error where `is_too_large` is true
