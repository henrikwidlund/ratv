# connection-lifecycle Specification

## Purpose

Gives the Companion and MRP clients the same rules for connect, time limits, the outbox of
requests, close and drop, so that no call or close can wait without a limit.

## Requirements

### Requirement: Client options have fixed defaults
`ClientOptions::default()` SHALL give `timeout` 5 s, `connect_timeout` `None` (use `timeout`),
`stall_timeout` `None`, `write_timeout` 10 s, `max_silent_timeouts` 2, `state_wait` 1 s,
`skip_only_apps` with `com.disney.disneyplus`, name `ratv`, model `iPhone14,3`, OS version `17.0`
and OS build `21A329`. `device_id` and `unique_identifier` SHALL default to `None`.
`ClientOptions` SHALL be `#[non_exhaustive]`. How `state_wait` and `skip_only_apps` act is in
`playback-control`.

#### Scenario: Default options
- **WHEN** a caller connects with `ClientOptions::default()`
- **THEN** each request waits at most 5 s for its answer and each write at most 10 s

### Requirement: Zero time limits are refused
A connect SHALL fail with `Error::InvalidArgument` before it opens a connection or sends anything
when `timeout` (`Argument::Timeout`), `connect_timeout` (`Argument::ConnectTimeout`),
`stall_timeout` (`Argument::StallTimeout`) or `write_timeout` (`Argument::WriteTimeout`) is zero.
`timeout` SHALL be checked first, also when `connect_timeout` is set.

#### Scenario: A zero write limit
- **WHEN** `connect` is called with `write_timeout` set to zero
- **THEN** it fails with `Error::InvalidArgument(Argument::WriteTimeout)` and the device receives nothing

### Requirement: Each connect step has a time limit
Each connect step (the TCP connect, each pair-verify step and each setup step) SHALL wait at most
`connect_timeout`, or `timeout` when `connect_timeout` is `None`. A required step that reaches the
limit SHALL fail the connect with an error for which `Error::is_timeout` is true: `Error::Timeout`,
or in Companion pair verify an `Error::PairingStep` whose cause is `Error::Timeout`.

#### Scenario: A device that never answers pair verify
- **WHEN** `connect_timeout` is 1 s and the device accepts the TCP connection but never answers pair verify
- **THEN** `connect` fails after about 1 s with an error for which `Error::is_timeout` is true

### Requirement: A stalled connect starts again one time
When `stall_timeout` is set and below the connect step limit, the first try SHALL use it as the
limit of each step. When a step of that try stalls, the connect SHALL start again one time with the
full step limit. A step stalls when its error has the root cause `Error::Timeout`: no answer in
time, or a write that reached its limit. Without `stall_timeout`, or when it is not below the step
limit, the connect SHALL NOT start again.

#### Scenario: A lost packet right after the network came up
- **WHEN** `stall_timeout` is 1 s, `connect_timeout` is 5 s and the first try gets no answer to RECORD
- **THEN** the library opens new connections and tries again with 5 s per step

#### Scenario: A second stall
- **WHEN** both tries stall
- **THEN** `connect` fails and no third try is made

### Requirement: A connect on a given stream does not start again
`companion::Client::connect_stream` SHALL NOT start again after a stall, because the stream cannot
be opened again. It SHALL still refuse a zero `stall_timeout`. It SHALL NOT use `stall_timeout` as a
limit: each step waits the full connect step limit.

#### Scenario: A stall on a given stream
- **WHEN** `stall_timeout` is set and a step of `connect_stream` stalls
- **THEN** `connect_stream` fails and makes no second try

### Requirement: Each write has a time limit
Each write to the device SHALL wait at most `write_timeout` for the device to read. A write that
reaches the limit SHALL end the connection, and `closed` SHALL return `Error::Timeout`. The MRP
TEARDOWN write SHALL share the 1 s close limit instead, and a failure there SHALL be ignored.

#### Scenario: A device that stops reading
- **WHEN** the device stops reading and the outbox holds more than the socket buffers take
- **THEN** after `write_timeout` the connection closes and `closed` returns `Error::Timeout`

### Requirement: A blocked write during connect
During connect, a step whose write blocks SHALL fail at the shorter of `write_timeout` and the step
limit, and the connect SHALL fail with an error for which `Error::is_timeout` is true:
`Error::Timeout`, or in Companion pair verify an `Error::PairingStep` whose cause is
`Error::Timeout`. A Companion start request can still be written in the background until the
dropped client ends.

#### Scenario: A device that stops reading during connect
- **WHEN** the device stops reading while connect sends a step
- **THEN** connect fails at the shorter of `write_timeout` and the step limit with an error for which `is_timeout` is true

### Requirement: A request has a time limit
A request SHALL wait at most `timeout` for its answer. A request that is still in the outbox at the
limit SHALL be removed and fail with `Error::SendTimeout`. A request that left the outbox and got
no answer SHALL fail with `Error::NoAnswer`. What each error says about the send is in
`error-model`. In both cases the connection SHALL stay open, unless the silent timeout rule of
`companion-connection` closes it. When the future of a request is dropped, the request may still
be sent.

#### Scenario: A request behind a blocked write
- **WHEN** a write blocks and a new request is still in the outbox after `timeout`
- **THEN** the request fails with `Error::SendTimeout` and is never sent

### Requirement: The outbox is limited to 1 MiB
Each client SHALL keep messages that are not sent yet in one outbox. When the outbox already holds
more than 1 MiB, a new message SHALL fail with `Error::QueueFull` and SHALL NOT be sent. The
outbox can grow past 1 MiB by one message.

#### Scenario: A full outbox
- **WHEN** the device does not read and the outbox holds more than 1 MiB
- **THEN** the next request fails with `Error::QueueFull` and is not sent

### Requirement: The session stop skips the outbox limit
The Companion close messages of `close` and of the drop of the last clone SHALL be queued also
when the outbox is full: `TVRCSessionStop`, the `_interest` events that remove the
registrations, `_tiStop`, `_touchStop` and `_sessionStop`. Which of them a close sends is in
`companion-connection`. The other messages that skip the limit are in `keys-and-touch` and
`siri-voice-input`.

#### Scenario: Close with a full outbox
- **WHEN** the Companion outbox is full and `close` is called
- **THEN** `TVRCSessionStop` and `_sessionStop` are still queued and sent when the device reads

### Requirement: Waiting requests end when the connection closes
When the connection closes while a request waits, the request SHALL fail at once and SHALL NOT wait
for its time limit. The error it gets, and what that error says about whether the request was sent,
is in `error-model`.

#### Scenario: The device closes while a request waits
- **WHEN** a request was written and the device closes the connection before it answers
- **THEN** the request fails at once, before `timeout` has passed

### Requirement: Close waits for a clean close
`close` SHALL end the session and close the connections of all clones, and return after the close.
It SHALL return `Ok` at once when the connection is already closed. When this future is dropped,
the close SHALL still happen. Calls on other clones while it runs can return `Ok` and not be sent.

#### Scenario: Close and then a call
- **WHEN** `close` returned and a caller presses a button on a clone
- **THEN** the call fails with `Error::Closed`

### Requirement: Close has a limit when the device does not read
Each write of the outbox during `close` SHALL take at most `write_timeout`. So when the device does
not read, MRP `close` SHALL return within about one or two `write_timeout` plus 1 s, and Companion
`close` within about `timeout` plus one or two `write_timeout` plus 1 s.

#### Scenario: Close when the device does not read
- **WHEN** the device stops reading and a caller calls MRP `close` with `write_timeout` 2 s
- **THEN** `close` returns within about 5 s

### Requirement: A clean close lets the device read all data
A clean close SHALL shut down the write side and read until the device closes the connection, a
read fails, or 1 s has passed. Only then SHALL the socket be closed, so that no reset makes the
device lose data that it has not read yet.

#### Scenario: Close after the last message
- **WHEN** `close` returns
- **THEN** the device has read every message sent before `close`, and it sees a normal close, not a reset

### Requirement: Drop of the last clone closes in the background
When the last clone of a client is dropped, the background task SHALL close as for `close`, in the
background, while the runtime runs, without a wait for the answers to the Companion close
messages. A task that still runs 1 s after the drop SHALL be dropped, which drops its sockets.
Some guards hold a clone and so keep the connection open: see `keys-and-touch` and
`siri-voice-input`.

#### Scenario: Drop of the last clone
- **WHEN** the last clone of a client is dropped while the runtime runs
- **THEN** within about 1 s the connection closes, and the device sees a normal close, not a reset

#### Scenario: Close messages of a drop
- **WHEN** the last clone of a Companion client is dropped
- **THEN** the device receives the same close messages as for `close`, in the same order, with `_sessionStop` last

### Requirement: A connection that fails closes cleanly
When the background task ends with an error, it SHALL first set the reason, so `closed` returns at
once, and then close the connections cleanly within 1 s. MRP SHALL NOT send TEARDOWN in this case.

#### Scenario: The device stops answering feedback
- **WHEN** the MRP task ends with `Error::NoAnswer("feedback")`
- **THEN** `closed` returns that error before the connections are closed, and no TEARDOWN is sent

### Requirement: A failed connect closes what it opened
A connect that fails before the background task starts SHALL close its open connections cleanly,
within 1 s, before it returns. MRP SHALL first send TEARDOWN when pair verify is done. When a step
stalled, the connections SHALL be dropped at once, so that the new try does not wait.

#### Scenario: The data port refuses the connection
- **WHEN** the MRP data port that the device named refuses the TCP connect
- **THEN** the library sends TEARDOWN, closes the control and event connections cleanly, and `connect` fails with `Error::Io`

#### Scenario: No device info in time
- **WHEN** the device never answers `DEVICE_INFO`
- **THEN** `connect` fails with `Error::Timeout` and the three connections are dropped without TEARDOWN

### Requirement: A Companion connect that fails at a start request closes in the background
A Companion connect that fails after the background task started, at a start request, SHALL drop its
client and return without a wait for the close. The task SHALL then close as when the last clone is
dropped: when the session started, it sends the close messages that `companion-connection` gives
for the state of the connection, with `_sessionStop` last; when the session did not start, it
sends no close message. It closes cleanly in the background within 1 s.

#### Scenario: A Companion start request fails after the session started
- **WHEN** the device answers `_sessionStart`, `TVRCSessionStart`, `_touchStart` with an `_i`, `_tiStart` and `FetchMediaControlStatus` without an error, and then answers `_systemInfo` with an error
- **THEN** `connect` fails with that error without a wait for the close, and in the background the library sends `TVRCSessionStop`, the seven `_interest` events with `_deregEvents` of the status form, `_tiStop`, `_touchStop` and `_sessionStop` in this order, and closes the connection cleanly within about 1 s

#### Scenario: A Companion start request fails in the legacy form
- **WHEN** the device answers `_sessionStart`, `TVRCSessionStart`, `_touchStart` with an `_i` and `_tiStart`, answers `FetchMediaControlStatus` with an error or not at all, and answers `_systemInfo` with an error
- **THEN** `connect` fails with the `_systemInfo` error, and in the background the library sends `TVRCSessionStop`, eight `_interest` events with `_deregEvents`, with `_iMC` after `MediaControlStatus`, `_tiStop`, `_touchStop` and `_sessionStop` in this order

#### Scenario: The session did not start
- **WHEN** the device answers `_sessionStart` with an error
- **THEN** `connect` fails with that error, and the device receives no `TVRCSessionStop`, no `_interest` event with `_deregEvents` and no `_sessionStop`

### Requirement: A dropped connect future closes the connection
When a `connect` future is dropped before it ends, a Companion connection SHALL close at once during
pair verify and else as when the client is dropped. MRP connections SHALL close at once, without
TEARDOWN.

A Companion session SHALL count as started once the library reads a valid `_sessionStart`
answer within the connect step limit, also while other start requests wait. A dropped `connect`
future SHALL then send the close messages that `companion-connection` gives for the state at
the drop.

#### Scenario: A canceled MRP connect
- **WHEN** a caller drops the future of `mrp::Client::connect` while it waits for the device info
- **THEN** all open connections close and no TEARDOWN is sent

#### Scenario: A canceled Companion connect before the session started
- **WHEN** the device holds the answer to `_sessionStart`, and the caller drops the future of `connect`
- **THEN** the connection closes, and the device receives no `TVRCSessionStop`, no `_interest` event with `_deregEvents` and no `_sessionStop`

#### Scenario: A session start answer without a session id
- **WHEN** the device answers `_sessionStart` without `_sid`
- **THEN** `connect` fails with the `InvalidField("_sid")` error, and the device receives no `TVRCSessionStop`, no `_interest` event with `_deregEvents` and no `_sessionStop`

#### Scenario: A canceled Companion connect before the text registration
- **WHEN** the device answers `_sessionStart` without an error and holds the answer to `TVRCSessionStart`, and the caller drops the future of `connect`
- **THEN** in the background the library sends `TVRCSessionStop`, the four `_interest` events with `_deregEvents` of `companion-connection` and `_sessionStop` in this order, and no `_tiStop`, no `_touchStop` and no `_interest` event for `_tiStarted`, `_tiStopped` or `_tiC`

#### Scenario: A canceled Companion connect after the text registration
- **WHEN** the device answers `_sessionStart`, `TVRCSessionStart` and `_touchStart` with an `_i` without an error, holds the answer to `_tiStart`, and the caller drops the future of `connect`
- **THEN** in the background the library sends `TVRCSessionStop`, the seven `_interest` events with `_deregEvents` of `companion-connection`, `_touchStop` and `_sessionStop` in this order, and no `_tiStop`

### Requirement: Closed returns the reason of the close
`closed` SHALL wait until the connection closes and return the error that closed it, or `None`
after `close` or a drop. It SHALL return at once when the connection is already closed. After
`close`, it can still return a write error or `Error::NoAnswer` when the device did not read, or
`Error::Disconnected` when the device closed first. A task that panics SHALL also close, and
`closed` then returns `Error::TaskPanicked`.

#### Scenario: The device closes the connection
- **WHEN** the device closes the Companion connection
- **THEN** `closed` returns `Error::Disconnected`

#### Scenario: The background task panics
- **WHEN** the background task of a connection panics
- **THEN** the connection closes, and `closed` returns `Error::TaskPanicked`

### Requirement: Receivers close with the connection
When the background task ends, its `watch` receivers (now playing, volume) SHALL keep the last value
and close, and its `broadcast` receivers (`events`, `messages`) SHALL close. A receiver taken from
a closed client SHALL be closed at once.

#### Scenario: Events after a close
- **WHEN** the connection closes while a caller waits on `events().recv()`
- **THEN** the call returns `RecvError::Closed`

### Requirement: is_connected is true until the close
`is_connected` SHALL return true from the end of `connect` until the connection closes, for any
reason.

#### Scenario: After the device disconnects
- **WHEN** the device closes the connection
- **THEN** `is_connected` returns false on every clone

### Requirement: Clones share one connection
`companion::Client` and `mrp::Client` SHALL be fast to clone. All clones SHALL share one
connection and one background task, and calls from several tasks at the same time SHALL each get
their own answer.

#### Scenario: Requests from two tasks
- **WHEN** two tasks send requests on two clones at the same time
- **THEN** each task gets the answer to its own request

### Requirement: The identity sent to the device comes from the credentials
When `device_id` is `None`, the library SHALL send a device id made from the client id of the
credentials: the same MAC address on each connect, locally administered and unicast. When
`unique_identifier` is `None`, MRP SHALL send a UUID v4 made from the client id in the same way.
Some tvOS versions close a connection whose device id changed between connects.

#### Scenario: Two connects with the same credentials
- **WHEN** a caller connects two times with the same credentials and default options
- **THEN** the device receives the same device id both times

### Requirement: MAC addresses have one text format
`MacAddress` SHALL parse six pairs of hex digits, upper or lower case, separated by five `:` or five
`-`. Mixed separators, spaces or other text SHALL fail with
`Error::InvalidArgument(Argument::MacAddress)`. `Display` SHALL write upper case digits with `:`.

#### Scenario: Parse and show
- **WHEN** a caller parses `aa-bb-cc-dd-ee-0f`
- **THEN** the result shows as `AA:BB:CC:DD:EE:0F`

#### Scenario: Mixed separators
- **WHEN** a caller parses `aa:bb-cc:dd:ee:ff`
- **THEN** it fails with `Error::InvalidArgument(Argument::MacAddress)`

### Requirement: TCP connections find a device that is gone
Each TCP connection to the device SHALL turn off Nagle's algorithm and turn on keepalive with the
first probe after 10 s idle. On systems that support probe settings (Android, DragonFly BSD,
FreeBSD, Fuchsia, illumos, iOS, Linux, macOS, NetBSD, tvOS, visionOS, watchOS and Windows), it SHALL
then send a probe every 5 s and fail after 3 probes. Other systems keep their own probe values.
Options that the system refuses SHALL be skipped.

#### Scenario: A device that lost power
- **WHEN** the device loses power while an idle Companion connection is open, on a system that supports probe settings
- **THEN** the connection fails after about 25 s and `closed` returns an I/O error

### Requirement: Sent data has a time limit on Linux and Android
On Linux and Android, sent data that the device does not acknowledge within 25 s SHALL fail the
connection.

#### Scenario: A device that lost power during a write
- **WHEN** the device loses power while sent data of an idle Companion connection waits for an acknowledgement, on Linux
- **THEN** the connection fails after about 25 s and `closed` returns an I/O error

### Requirement: An empty AirPlay password is refused
A connect SHALL fail with `Error::InvalidArgument(Argument::Password)` before it opens a
connection or sends anything when `ClientOptions::airplay_password` is set to an empty text.
This SHALL hold for every connect call, also for one that connects only Companion. A text that
is not empty SHALL be accepted as it is.

#### Scenario: An empty password
- **WHEN** `connect` is called with `airplay_password` set to an empty text
- **THEN** it fails with `Error::InvalidArgument(Argument::Password)` and the device receives nothing

#### Scenario: A password of one blank
- **WHEN** `connect` is called with `airplay_password` set to one blank
- **THEN** the connect does not fail with `Error::InvalidArgument`
