# logging-and-privacy Specification

## Purpose

Defines what the library logs, at which level and in which span, and which secrets it never
puts in logs or `Debug` output, and which personal data it keeps out of logs and `Debug` output.

## Requirements

### Requirement: Logs use tracing and only the ratv crate logs
The `ratv` crate SHALL log with `tracing`. The protocol crates (`ratv-codec`, `ratv-hap`,
`ratv-companion`, `ratv-airplay`, `ratv-mrp`, `ratv-discovery`) SHALL NOT log. The features that
build `tracing` are listed in `build-features-and-platforms`.

#### Scenario: A connection with trace logs on
- **WHEN** a caller connects and sends requests with trace logs on
- **THEN** every log line has the target `ratv` or a target that starts with `ratv::`

### Requirement: Log levels have fixed meanings
The library SHALL log at `warn` only when something went wrong but it continues: a frame of another
type than `NO_OP` skipped while it waits for a pairing reply. It SHALL log at `debug` connect,
disconnect, handshake and pairing steps, failed or timed out requests, invalid or ignored messages,
the end of a scan and Siri steps, and at `trace` each message sent and received with its kind or id.
No event SHALL be at `info` or `error`; only the `session` spans have level `error`.

#### Scenario: A NO_OP frame before a pairing reply
- **WHEN** the device sends a `NO_OP` frame before the pairing reply
- **THEN** the library logs it at `debug`, not at `warn`

#### Scenario: An unknown device event
- **WHEN** the device sends a Companion event that the library does not know
- **THEN** the library logs its id at `debug` and drops it

### Requirement: Some ignored Companion data is logged only at trace
A received Companion frame of a type other than encrypted OPACK SHALL be logged at `trace` as
"ignoring frame". A media control event of the form that the connection does not use
(`MediaControlStatus` in the legacy form, `_iMC` in the status form; see `playback-control`),
or one that comes before the form is set, SHALL NOT get the `debug` line for an unknown event,
because the form in use gives the same data.

#### Scenario: A MediaControlStatus event
- **WHEN** the connection uses the legacy media control form and the device sends a `MediaControlStatus` event with debug logs on
- **THEN** no `debug` line says that the event was ignored

#### Scenario: An event before the form is set
- **WHEN** the device sends a `MediaControlStatus` event before it answers the `FetchMediaControlStatus` of the connect, with debug logs on
- **THEN** no `debug` line says that the event was ignored

#### Scenario: An _iMC event in the status form
- **WHEN** the connection uses the status media control form and the device sends an `_iMC` event with debug logs on
- **THEN** no `debug` line says that the event was ignored

### Requirement: Each connection and pairing has a session span
Each connection and pairing SHALL run in a span named `session` with the fields `protocol`
(`companion`, `mrp`, `companion pairing` or `airplay pairing`), `id` (unique in the process) and,
when there is an address, `addr`. A connection or pairing on a given stream SHALL have no `addr`.
All logs of that connection, also from its background task, SHALL be in this span.

#### Scenario: Two connections
- **WHEN** a caller connects Companion and MRP to the same device
- **THEN** the log lines of each connection carry its own `session` span with its own `id`

### Requirement: Session spans are on at every level
`session` spans SHALL have level `error` and target `ratv::log`, so that they are on at every log
level except `off`, and a `warn` line keeps the span fields with a filter at `info` or `warn`. A
filter for only one other module, for example `ratv::mrp=debug`, turns the spans off.

#### Scenario: A filter at warn
- **WHEN** the filter is `ratv=warn` and a pairing logs a `warn` line
- **THEN** the line shows the `protocol`, `id` and `addr` of its `session` span

### Requirement: Span events show the span level
The `session` spans SHALL keep level `error` with any subscriber. So a subscriber with span events
on, for example `FmtSpan::NEW`, shows these events at level `ERROR`, and with the `log` feature of
`tracing` and no `tracing` subscriber, each new `session` span is a `log` record at level `error`.

#### Scenario: Span events on
- **WHEN** a subscriber with `FmtSpan::NEW` and a filter at `info` sees a connect
- **THEN** the new `session` span shows as an event at level `ERROR`

### Requirement: AppleTv connects have a parent span
`AppleTv::connect` and `AppleTv::connect_missing` SHALL run in a `session` span with
`protocol="apple tv"`, an `id` and no `addr`. The spans of the protocol connections they open SHALL
be inside it. After `connect_missing`, protocols that stayed open SHALL keep the span of the
earlier connect.

#### Scenario: One protocol fails to connect
- **WHEN** `AppleTv::connect` connects Companion and the MRP connect fails
- **THEN** the log line about the failed protocol is inside the `apple tv` span

### Requirement: Secrets and personal data are not logged
Without the feature `sensitive-logs`, the library SHALL NOT log credentials, keys, PINs, text
input, account data or audio. Message logs SHALL name a message by its kind or id and its
transaction id or identifier, not by its content. The Companion lines for a received message and
for an invalid OPACK payload SHALL also give the size.

#### Scenario: Text input
- **WHEN** a caller sets the text of a text field with trace logs on
- **THEN** no log line holds that text

### Requirement: MRP messages during Siri are logged without content
Without the feature `sensitive-logs`, the MRP `debug` line for each message sent or received during
Siri SHALL hold only the message type, its name, the time since Siri started and, for a received
message, the error. Voice packets SHALL NOT get this line; only the first voice packet SHALL get a
`debug` line, with the time and the audio length.

#### Scenario: Message received during Siri
- **WHEN** the device sends an MRP message while Siri is active and debug logs are on
- **THEN** the log line holds the message type, its name, the time since Siri started and the error, and no message fields

### Requirement: PINs and credential keys are never logged
The PIN and the credentials, in text, hex or byte string form, SHALL NOT be in any log line, also
with the feature `sensitive-logs`.

#### Scenario: Pairing with sensitive logs
- **WHEN** a caller pairs and connects with `sensitive-logs` on and trace logs on
- **THEN** no log line holds the PIN or the secret key of the credentials

### Requirement: The sensitive-logs feature adds full messages
With the feature `sensitive-logs`, the library SHALL also log each full received message at
`trace`, and the fields of MRP messages sent and received during Siri at `debug`, without the
audio. The feature is for tests and debugging only, because these logs can hold personal data.

#### Scenario: A received Companion message
- **WHEN** `sensitive-logs` is on and the device sends a Companion message
- **THEN** a `trace` line holds the whole decoded message

### Requirement: Debug of the connection buffers shows lengths only
`Debug` of the Companion connection state, the AirPlay channel, the AirPlay data stream and the
outbox of the Companion and MRP clients SHALL show only buffer lengths, flags, counters and
limits, because their buffers can hold plain text and audio. So `Debug` of `companion::Client`,
`mrp::Client` and `AppleTv` SHALL show no message bytes. `Debug` of a `ButtonHold` SHALL show the
button, not the client. This holds with and without the feature `sensitive-logs`.

#### Scenario: Debug of a connection with buffered data
- **WHEN** a caller formats the Companion connection state with `{:?}` while its buffers hold a message
- **THEN** the output shows the buffer lengths and not the message bytes

#### Scenario: Debug of a client with queued text
- **WHEN** a caller formats an `AppleTv` with `{:?}` while text input waits in the outbox
- **THEN** the output shows the outbox length and not the text

### Requirement: Field dumps are bounded
The field text of an MRP message for logs (`ratv_mrp::Fields`) SHALL show messages nested deeper
than 8 levels as bytes, stop with `...` after 256 fields and plist items, show strings longer
than 128 bytes, and protobuf bytes that are not short text, a binary plist or a valid message, as
their length only, and show data that is not valid protobuf as `invalid(<length>)`.

#### Scenario: A plist string of 300 bytes
- **WHEN** a field holds a binary plist with a 300-byte string
- **THEN** the field text shows `string(300)` for it

### Requirement: Debug of account data and text input shows lengths only
`Debug` of `ratv_companion::Account` SHALL show the lengths of its id and name. `Debug` of
`ratv_companion::text_input::TextPayload` and of `TextField` SHALL show the lengths of the
texts and of the title and whether a session UUID is there, not their content, also with the
feature `sensitive-logs`. The secure flag and the payload version SHALL be shown as they are.

#### Scenario: Debug of an account
- **WHEN** a caller formats an `Account` with id `id-123` and name `Jane Doe` with `{:?}`
- **THEN** the output is `Account { id_len: 6, name_len: 8 }`

#### Scenario: Debug of a text session
- **WHEN** a caller formats a `TextPayload` with the version 1, a session UUID, the text `typed secret` before the cursor, no text after it, the title `Search` and the secure flag true with `{:?}`
- **THEN** the output is `TextPayload { version: Some(1), uuid: true, text_before_len: Some(12), text_after_len: Some(0), title_len: Some(6), secure: Some(true) }`

#### Scenario: Debug of a text payload with only a session UUID
- **WHEN** a caller formats a `TextPayload` with no version, a session UUID and no other part with `{:?}`
- **THEN** the output is `TextPayload { version: None, uuid: true, text_before_len: None, text_after_len: None, title_len: None, secure: None }`

#### Scenario: Debug of a text field
- **WHEN** a caller formats a `TextField` with the text `typed secret` before the cursor, no text after it, the title `Search` and the secure flag true with `{:?}`
- **THEN** the output is `TextField { text_before_len: 12, text_after_len: 0, title_len: Some(6), secure: Some(true) }`

### Requirement: Text input events carry no text
`Event::TextInputStarted`, `Event::TextInputStopped` and `Event::TextInputChanged` SHALL carry no
text and no other data of the text field. A caller reads the field with `text` or `text_field`.

#### Scenario: Debug of a text changed event
- **WHEN** the device sends a `_tiC` event for a field that holds `typed secret` and a receiver formats the event with `{:?}`
- **THEN** the output is `TextInputChanged`

### Requirement: The text state of the device is logged only with sensitive-logs
The text, the title and the session UUID of a text payload of the device, and the kept text
state, are text input: without the feature `sensitive-logs`, no log line SHALL hold them, at any
level. A payload that the library cannot read or does not use SHALL be logged at `debug` with the
reason only, for example the name of the field or the version. Of the text state, `Debug` of
`companion::Client` and of `AppleTv` SHALL show only whether a text field is kept, also with
`sensitive-logs`.

#### Scenario: The user types on the device
- **WHEN** the device sends a `_tiC` event for a field with the title `Search` that holds `typed secret`, with trace logs on and without `sensitive-logs`
- **THEN** no log line holds `typed secret` or `Search`

#### Scenario: A payload that is not a plist
- **WHEN** the device sends a `_tiStarted` event whose `_tiD` holds the bytes of `typed secret` and is not a binary plist, with trace logs on and without `sensitive-logs`
- **THEN** a `debug` line names `_tiD`, and no log line holds `typed secret`

#### Scenario: Debug of a client with a kept text field
- **WHEN** a caller formats a `companion::Client` and an `AppleTv` with `{:?}` while a field with the title `Search` that holds `typed secret` is kept
- **THEN** no output holds `typed secret`, `Search` or the bytes of the session UUID

### Requirement: Debug of the text parts and of a text edit shows lengths only
`Debug` of `ratv_companion::text_input::TextDocument`, `TextTraits` and `TextEdit` SHALL show the
lengths of their texts, not the texts, also with the feature `sensitive-logs`. Counts, the
revision and the secure flag SHALL be shown as they are.

#### Scenario: Debug of a text document
- **WHEN** a caller formats a `TextDocument` with the text `typed secret` before the cursor and no text after it with `{:?}`
- **THEN** the output is `TextDocument { before_len: 12, after_len: 0 }`

#### Scenario: Debug of text traits
- **WHEN** a caller formats a `TextTraits` with the title `Search` and the secure flag true with `{:?}`
- **THEN** the output is `TextTraits { title_len: Some(6), secure: Some(true) }`

#### Scenario: Debug of a text edit
- **WHEN** a caller formats a `TextEdit` with the delete count 3, the text `de` and the revision 1 with `{:?}`
- **THEN** the output is `TextEdit { delete: 3, insert_len: 2, revision: 1 }`

### Requirement: Debug of an app shows the image length only
`Debug` of `ratv_companion::App` SHALL show the bundle id, the name, the type and the genre, and
the length of the image in bytes, not the bytes of the image. This holds with and without the
feature `sensitive-logs`.

#### Scenario: Debug of an app with an image
- **WHEN** a caller formats an `App` with the bundle id `com.example.app`, the name `Example`, an image of 5000 bytes, type 2 and genre 17 with `{:?}`
- **THEN** the output is `App { bundle_id: "com.example.app", name: "Example", image_len: Some(5000), app_type: Some(2), genre: Some(17) }`

#### Scenario: Debug of an app without an image
- **WHEN** a caller formats an `App` of `apps` with `{:?}`
- **THEN** the output has `image_len: None`

### Requirement: The AirPlay password is never logged
The AirPlay password, the hash made from it and the value of the `Authorization` header SHALL NOT
be in any log line, also with the feature `sensitive-logs`. `Debug` of `ClientOptions` and of the
RTSP session state SHALL NOT show the password, the hash or the header value. The library SHALL
log one `debug` line `password challenge`, with no values, for each password challenge, also
when no password is set.

#### Scenario: Connect with sensitive logs
- **WHEN** a caller connects with a password, `sensitive-logs` on and trace logs on
- **THEN** no log line holds the password, the hash or the `Authorization` value, and one line says `password challenge`

#### Scenario: Debug of the options
- **WHEN** a caller formats `ClientOptions` with a password set with `{:?}`
- **THEN** the text does not hold the password

#### Scenario: Challenge without a password
- **WHEN** the device asks for a password, no password is set and debug logs are on
- **THEN** one line says `password challenge`

### Requirement: The pairing password is never logged
The password given to `PinPrompt::finish_with_password` SHALL NOT be in any log line, also with
the feature `sensitive-logs`.

#### Scenario: Pairing with the password and sensitive logs
- **WHEN** a caller pairs with `finish_with_password`, `sensitive-logs` on and trace logs on
- **THEN** no log line holds the password
