# Design

## Context

Current State Analysis at commit `2634dc5`.

Measured on macOS on 2026-12-29: `cargo +nightly fuzz run <target> <empty folder> --
-max_total_time=60 -max_len=16384`, one run for each target, then `cargo +nightly fuzz coverage`
on the kept inputs and `llvm-cov show`. "Never" means a line count of 0. The body of
`fuzz_target!` gets no line counts, only the closures in it. Not checked: the same runs on Linux,
where the weekly job runs.

| Target | Kept inputs | What the run never reached |
|---|---|---|
| `companion` | 532 | `crates/ratv-companion/src/message.rs`: the arms of `kind` (`:111` to `:114`), `xid` (`:124`), the body of `error` (`:152` to `:162`), the session id (`:247`), the flags (`:566`), the volume (`:577`, `:581`), the map of `apps_response` (`:768`), `app_details_response` after its first step (`:808` to `:845`), the map of `accounts_response` (`:898`), the filter of `string_pairs` (`:912`), the loop of `has_toggle_captions` (`:991` to `:1009`), `siri_status_enabled` (`:1033`), `siri_info_enabled` (`:1037`), and `Event::parse` (`:1444`, and `:1448` to `:1475`). `AttentionState::from_code` (`:942`) never. `crates/ratv-companion/src/text_input.rs`: `payload` from `:112` on, because the message never has `_tiD` as data; the goal here is `:112` to `:122`, the rest is in the `archive` row. |
| `archive` | 285 | `crates/ratv-companion/src/text_input.rs`: `payload` after the decode (`:123` to `:153`), because the input is never a whole plist; `secure` (`:164`), `member` (`:180`), `dict_member` (`:189`). `crates/ratv-companion/src/message.rs`: `assistant_enabled` after its decode (`:1048` to `:1056`), so `Event::parse` never gives `SiriStatus`. `fuzz/fuzz_targets/archive.rs`: the compare of two payloads (`:150` to `:152`). Also never, and not a goal: the reader of the now playing archive (`crates/ratv-companion/src/now_playing.rs:112` to `:183`). |
| `datastream` | 147 | `crates/ratv-airplay/src/datastream.rs`: `poll` never returns data (`:126`). `mrp_data`: no data from the known layout (`:213`) and no full decode that passes (`:216` to `:221`). `known_layout_data`: the lengths of 2 and 4 bytes (`:236`, `:237`) and the trailer checks after the first three (`:255` to `:263`). |
| `dns` | 563 | `crates/ratv-discovery/src/dns.rs`: `parse` is reached in full; `Query`, `write_name` and `write_label` (`:53` to `:131`) never, because no follow-up query is built; of these `Query::split_last` (`:87` to `:94`) is not a goal. `crates/ratv-discovery/src/txt.rs`: `Txt::parse` and `get` never. `crates/ratv-discovery/src/collector.rs`: the calls of `instance` in `add` (`:346`, `:353` to `:360`), `instance` (`:376`), the loop of `follow_up_queries` (`:431` to `:443`), the closure of `missing` (`:459`), the closure of `complete_devices` (`:489`), the loop body of `build` (`:501` to `:539`), all getters of `Device` (`:143` to `:245`), `Address::socket_addr` (`:99`) and its `Display` (`:115`), `address_rank` (`:257`), `add_question` (`:281`). Not a goal: the split of a query above 1200 bytes (`:428`, `:439`, `:440`), which a short run is not expected to reach, and the limit of 1024 instances (`:380`), with the two lines that only it reaches (`:355`, `:360`). So the device loop of the target (`fuzz/fuzz_targets/dns.rs:102`) never runs. |
| `mrp` | 1504 | `crates/ratv-mrp/src/player.rs`: the cut in `merge_client` (`:881`), all of `merge_player` (`:899`), and in `Client::player_mut` the lines of a player with an identifier (`:1175`, `:1178`, `:1185` to `:1187`). In `check_active` (`fuzz/fuzz_targets/mrp.rs:200`) 11 of the 1504 inputs made an app active, none with a player message. In the frame loop the closure at `:338` never ran; it shows that no app was active there, and is not a goal of its own. Break checks on 2026-12-29, 3 runs of 60 s each, none reached: the two cuts, and an active app inside the frame loop (`:330`). |

Why the fuzzer does not get in:

- `companion`: a reader needs a dictionary with exact key texts (`_c`, `_tiD`, `AppInfos`,
  `deviceCapabilitiesV2`).
- `archive`: the input must be a whole binary plist with `$top`, `$objects` and exact member
  names. The `bplist` target had the same gap before the change `fuzz-reach`.
- `datastream`: the payload must be a whole binary plist. Bit 0 of the flags adds the start of
  the known layout, but the length, the offset table and the trailer must still fit.
- `dns`: the name of a record must end with the name of a known service, for example
  `._airplay._tcp.local`, written as DNS labels.
- `mrp`: a kept message is cut only above 4096 bytes (`MAX_KEPT_LEN`, `player.rs:21`), and the
  inputs of a short run are small. `check_active` reads the whole input as the path, so the same
  bytes are also the frame list, and no frame list makes an app active.

The targets today:

- `fuzz/fuzz_targets/companion.rs:52`: the low two bits of the first byte give the number of
  chunk sizes (`chunks::split_sizes`). Bits 2 to 7 of that byte are not used. The rest is fed as
  frames: plain, encrypted, and sealed as the device seals them. Each frame is read by each
  reader (`:84` to `:119`).
- `fuzz/fuzz_targets/datastream.rs:81`: the first byte holds flags, bits 0 to 3. Bits 4 to 7 are
  not used. The data must be equal to `params.data` of a full decode of the payload (`:120`).
- `fuzz/fuzz_targets/dns.rs:20`: `dns::parse`, then 12 pairs of sources, each with a new
  collector (`:62`).
- `fuzz/fuzz_targets/mrp.rs:230`: `check_active`, then the frame loop with a new state.
- `fuzz/fuzz_targets/archive.rs:203`: the input as it is goes into the now playing event, the
  `SiriStatus` event (`:295`), the text payloads (`text_payloads`, `:140`), the text edits and
  the MRP info dictionary.

The model is the archived change `fuzz-reach` (`bplist`, `http`, `credentials`).

## Goals / Non-Goals

**Goals:**
- In a 60 s run with no stored corpus, each of the five targets reaches the code of the table
  above.
- The reach of each new check is proved as ADR 0050 says.

**Non-Goals:**
- A change to the library code. No public API changes, so the change is not breaking.
- A change to the fuzz workflow, a dictionary or a stored corpus (ADR 0049).
- Code that no target calls: the writers of `message.rs` and `text_input.rs` (`Outgoing`),
  `DataStream::send` and `write_payload`, `dns::Response`.
- The decoders of OPACK and of the binary plist. They have their own targets (`opack`, `bplist`),
  so the built reads may use the encoders of the library.
- The targets `tlv8` and `txt`: their parsers are reached in full.
- The two other archives of the `archive` target: the now playing archive and the MRP info
  dictionary. A short run does not decode a now playing archive (see the table); the reach of
  the MRP info dictionary was not looked at. They need their own change.
- The targets `challenge`, `hap` and `opack`: not measured.
- The volume checks in the frame loop of the `mrp` target. Some of their closures never ran
  (`fuzz/fuzz_targets/mrp.rs:281` to `:311`). They need a device info message, which this change
  does not build.
- A proof on Linux.

## Decisions

### D1: The target builds the input, no dictionary and no seeds

ADR 0049, first and third decision. A field that the target adds is taken from the input where
the code behind it is still reached, so the error paths stay in reach.

In this design, a **field** is one length byte `L` and then `L % 32` bytes, or fewer at the end
of the input. At the end of the input a field is empty, and a single byte that is missing counts
as 0. This is the field of the `http` target.

The layouts below are the plan. A break check can show that a layout is too hard for a short
run. Then the layout is changed and this file is changed with it, as in the change `fuzz-reach`
(its D2).

### D2: `companion`: bit 2 of the first byte builds one message

With bit 2, the bytes after the chunk sizes are read as the parts of one message. The built frame
takes their place, and the input bytes that are left are put after it as they are. The steps
after that do not change. With bit 2 clear, the input is read as today.

The frame: one type byte from the input, the length in 3 bytes, and the payload. The payload is
an OPACK dictionary that the target builds as a `ratv_codec::opack::Value` and encodes.

Byte A, the message:

| Bits | Use |
|---|---|
| 0 to 1 | `_t`. 0: a value (see below). 1 to 3: that integer. |
| 2 to 5 | `_i`. 0 to 10: the event id with that index in a table in the target (the 11 constants of `message::event`). 11: `_tiStart`, the id of a request, which no reader of events takes. 12: a text field. 13: a value. 14 to 15: no `_i`. |
| 6 | Adds `_x` with a value. |
| 7 | Adds `_ec`, `_em` and `_ed`, each with a value. |

Byte B, the content: 0: no `_c`. 1: `_c` is a value. Else `_c` is a dictionary with `B % 8`
entries. An entry is a key byte and a value. The key byte is the index into a table of the keys
that the readers use (`_tiD`, `_tiV`, `_sid`, `_vol`, `MessageKeyVolume`, `MediaControlFlags`,
`_mcF`, `state`, `AppInfos`, `AppCountKey`, `_siriInfo`, `deviceCapabilitiesV2`, `_sv`,
`GuideSupportedKey`, `_i`), modulo the table length plus 1. The last index means a text field as
the key.

Bits 6 and 7 of byte B count only when `_c` is a dictionary (B is not 0 or 1). Bit 7 puts two
entries first: `AppInfos` with the bytes of a type 5 value (no type byte is read), and
`AppCountKey` with a value. Bit 6 puts `_tiD` with data of a field after them. The `B % 8` entries
come last. A reader takes the first entry with a key, so a later entry with the same key is not
read. Reason: with the table alone, the break check of place (a) failed (0 of 5 runs), and a
`_tiC` event with `_tiD` as data was reached below 10 s in only 1 of 5 runs.

A value is a type byte, modulo 10, and its bytes:

| Type | Value |
|---|---|
| 0 | Integer of 8 input bytes, little-endian |
| 1 | Float of the bits of 8 input bytes, little-endian |
| 2 | Boolean: the low bit of one input byte |
| 3 | Text of a field (bytes that are not UTF-8 are replaced) |
| 4 | Data of a field |
| 5 | Dictionary with one entry: a text field as the key, and a dictionary with the members `LocalizedAppName` (a text field), `ImageKey` (a data field), `ApplicationTypeKey` and `ApplicationGenreKey` (integers of one input byte). For each member, 2 bits of one input byte pick, the first member in the low bits: 0 not there, 1 the right type from the input, 2 an empty text, empty data or 0, 3 a boolean. Only pick 1 reads input bytes |
| 6 | Array: one input byte, modulo 4, is the number of values |
| 7 | Dictionary: one input byte, modulo 4, is the number of entries, each as an entry of the content |
| 8 | Text of 1 to 3 decimal numbers with `.` between them. One input byte, modulo 3, plus 1 is the count. The first number is 599 plus one input byte modulo 3, the second is 19 plus one input byte modulo 3, the third is the decimal number of 5 input bytes, little-endian, which can be too large for 32 bits. Only the numbers of the count read input bytes |
| 9 | Integer of one input byte, 0 to 255 |

Types 6 and 7 nest at most 3 deep. Below that they count as type 0. A built frame above the frame
limit of the target gives the same error as a frame of that size in the input; no check changes.

The bytes are read in this order: the type byte of the frame, byte A, the bytes of `_t`, `_i`,
`_x`, `_ec`, `_em` and `_ed` where byte A asks for them, byte B, the bytes of the two entries of
bit 7, the field of bit 6, and the entries of the content.

Type 8 gives the source versions around "600.20", so `has_toggle_captions` gets each order of
its compare. Type 4 under `_tiD` reaches the start of `text_input::payload`: the version and the
error of data that is no plist. Type 6 with data values under `deviceCapabilitiesV2` reaches
`siri_info_enabled`. The archives behind these two readers are built in the `archive` target
(D6), not here.

Alternative: both reads for each input, as the `bplist` target does. Rejected: the target feeds
each input 6 times, with encryption, so a second read for each input halves the speed.

Alternative: the target writes the OPACK bytes itself, so the decoder also sees forms that the
encoder does not write. Rejected: the decoder has its own target (`opack`), and the purpose here
is the readers behind it.

### D3: `datastream`: bit 4 of the flags builds the payload plist

With bit 4, the first byte after the chunk sizes is the shape, and the bytes after it are the
data. The target builds the payload from them. Bit 0 is then not used. Bit 3 comes first: with it
the bits 0, 1, 2 and 4 are not used. The checks after that do not change: the data must be equal
to `params.data` of a full decode.

| Bits | Use |
|---|---|
| 0 to 1 | Form. 0: the known layout, with the length as `write_payload` writes it. 1: the known layout, with the length as an integer object of the width of bits 2 to 3, also when the length does not fit (then its low bytes). 2: another layout, see bits 2 to 3. 3: form 0, and then one byte of the payload is replaced: the next 2 input bytes are the position, little-endian, modulo the length of the payload, and the next byte is the new byte. |
| 2 to 3 | Form 1: width 1, 2, 4 or 8. Form 2: the plist that the encoder of the library writes for 0: `{"params": {"data": data}, "x": 0}`; 1: `{"params": {"data": text}}`, with the data as text and bytes that are not UTF-8 replaced; 2: `{"x": {"data": data}}`; 3: `{"params": data}`. |
| 4 to 5 | Known layout: size of an offset, 1, 2, 4 or 8. |
| 6 to 7 | Not used. |

The known layout is the start `PAYLOAD_START`, the length, the data, 5 offsets of the given size
and the trailer of 32 bytes (`datastream.rs:147` to `:196`). The trailer always holds the true
start of the offset table, also when form 1 cuts the length. The 3 input bytes of form 3 come
before the data.

Form 3 reaches the trailer checks that fail and the full decode after them. Forms 0 and 1 reach
the data of the known layout. Form 2 reaches the full decode that passes.

### D4: `dns`: the target builds a response

New function `built(data) -> Vec<u8>`. The checks of the target today move to `check(msg)`. The
target calls `check(data)` and `check(&built(data))`.

Input of the second read:

| Bytes | Use |
|---|---|
| 0 | Number of records `n`, modulo 8 |
| fields | Label A, label B, host A, host B |
| rest | `n` records. A record is a shape byte and its bytes. |

The shape byte of a record:

| Bits | Use |
|---|---|
| 0 to 2 | Kind. 0: PTR. 1: SRV. 2: TXT with entries. 3: A. 4: AAAA. 5: TXT with a field as its data. 6: AAAA, and the target sets the first two bytes to `fe80`. 7: the type is the next 2 input bytes and the data is a field. |
| 3 to 4 | Service: the 4 entries of `ServiceKind::ALL` |
| 5 | Label A or B |
| 6 | Host A or B |
| 7 | Set: TTL 0. Clear: TTL 120 |

Names: an instance is the label, as one DNS label, and then the labels of the service name. A
host is the host field as one label and then `local`. An empty label field gives no instance
label: the name is the service name alone. An empty host field gives the host `local`. The bytes
of a label are not made valid UTF-8.

- PTR: the owner is the service name, the data is the instance.
- SRV: the owner is the instance. The data is 4 zero bytes, 2 input bytes for the port, and the
  host.
- TXT with entries: the owner is the instance. The next input byte, modulo 4, is the number of
  entries. An entry is read from a key byte and a field. The key byte is the index into a table
  of the keys that `Device` reads (`deviceid`, `UniqueIdentifier`, `rpMRtID`, `psi`, `model`,
  `rpMd`, `ModelName`, `osvers`, `features`), modulo the table length plus 1. The last index means
  no key: the entry is the field alone. Else the entry is the key, `=` and the field. For the keys
  `model` and `rpMd`, bit 7 of the same key byte makes the value `AppleTV`, the decimal number of
  one input byte, `,` and the field. Each entry is written with its length byte first.
  Bit 7 of the byte with the number of entries puts one more entry before them: `features=0x`
  and the low 6 bits of that byte as 2 hex digits, so the entry takes no other input byte. With
  bit 6 too, the entry is `features=0x`, the 8 hex digits of 4 input bytes, `,0x` and the 8 hex
  digits of 4 more input bytes. The break check (c) showed that a short run finds a field of hex
  digits under the key `features` too late: 1 of 5 runs was below 10 s.
- A and AAAA: the owner is the host. The data is 4 or 16 input bytes.
- Kinds 5 and 7: the owner is the instance.

The header has the id 0, the flags of a response and, in the answer count, the number of records
that were written. A record is left out only when its shape byte is missing; each other byte that
is missing counts as 0. The two pairs of `check` that split the message at its first byte add
nothing for a built message; the other pairs cover the scope ids. With a built message, no pair
gives one host both a link-local address with a scope id and one without.

Not built: questions and records in the other sections. No record is built with a compression
pointer or a data length that does not fit the type on purpose; kind 7 can give both, because its
type and its data come from the input (for example the type PTR and a field that starts with
`C0`). The read of the input as it is covers the rest, and `dns::parse` is reached in full today.

Alternative: `dns::Response` of the library. Rejected: its public methods fix the TTL and write
names from `&str`, so no TTL 0 and no label that is not UTF-8.

### D5: `mrp`: the target builds a path with a player, a message at the limit, and the state for the frames

The frame loop of the target moves to `check_frames(state, data)`. New function
`check_built(data)`. The target calls `check_active(data)`, `check_built(data)` and
`check_frames` with a new state and the whole input, as today.

Input of `check_built`:

| Bytes | Use |
|---|---|
| 0 | Shape |
| fields | Bundle id, more client bytes, player identifier, more player bytes |
| fields, only with bit 5 | Frame identifier, more state bytes |
| rest | Frames |

| Bits of the shape | Use |
|---|---|
| 0 | The path has a player |
| 1 | The player has the identifier field |
| 2 | A second message makes a kept message longer than the limit |
| 3 | With bit 2: 0 for the client, 1 for the player |
| 4 | A `SetNowPlayingClientMessage` for the client comes first |
| 5 | A `SetStateMessage` that the target builds comes before the frames |
| 6 to 7 | Not used |

Steps:

1. The client message is field 2 (the bundle id) and then the more client bytes as they are. The
   player message is field 1 (the identifier, with bit 1) and then the more player bytes as they
   are. So the input can add each other field, a second bundle id, or bytes that are not a
   message. The bundle id and the identifier go in as the bytes of the field; bytes that are
   not UTF-8 make the apply fail.
2. With bit 4, the target applies a `SetNowPlayingClientMessage` with the client message. Then it
   applies a `SetNowPlayingPlayerMessage` with the path, built as `check_active` builds it. When
   the apply of the client message fails, the path message is not applied.
3. With an active app: `check_kept`, and `check_path` with an empty origin name and the
   identifier 0. The path with a name from the input and the long paths of `check_active` are
   not checked here. Reason: speed. Measured on 2026-12-29, the two checks make the target take
   about half as long again for each input, and `check_active` runs them.
4. With bit 2 and an active app, the target applies a second `SetNowPlayingPlayerMessage`. Its
   path is the path of step 2 with one field appended: with bit 3 clear an icon URL (field 10)
   of `MAX_KEPT_LEN` bytes at the end of the client message, with bit 3 set a display name
   (field 2) of `MAX_KEPT_LEN` bytes at the end of the player message. With bit 3 set, the
   client message of this path holds only the bundle id of the active app, so the kept client
   message cannot change, and only the merge of the player can change the version. Each of the
   two long fields
   is made of ASCII bytes. So the message names the app and the player that step 2 made
   active, also when the more bytes hold a second bundle id or identifier. With bit 3 set, this
   step runs only when the active player has a kept message. The kept message must then be the
   cut form: a client with only the bundle id and the
   display name, a player with only the identifier. The version of the active player must
   change exactly when the kept message had more fields than the cut form, and `check_kept` and
   `check_path` run again. A client is not cut with a long display name, because the cut form
   keeps the display name.
5. `check_frames` runs with this state and the rest of the input. So the checks of the loop run
   with an active app from the first frame on. In the loop, `check_kept` and `check_path` run
   only for a frame that is a now playing message (`apply` gives `Ok(true)`). Each other frame
   does not change the state, so the kept messages and the path are the same as after the
   frame before it, and the steps 3 and 4 checked them before the first frame. Measured on
   2026-12-29: with `check_path` for each frame, the target took about 3 times as long for
   each input.
6. With bit 5, one frame that the target builds comes before the frames of step 5: a short run
   finds few frames that are a now playing message, so the two checks of the loop would run in
   few inputs. The frame is a `SetStateMessage` (type 4, field 9 of the frame). The message is
   the path of step 2 as its player path (field 9) and then the more state bytes as they are,
   so the input can add a playback state, an item or bytes that are not a message. The
   identifier of the frame (field 2) is the frame identifier field, with bytes that are not
   UTF-8 replaced; an empty field gives no identifier. `check_path` of the loop takes this
   identifier as the origin name. The origin identifier is the frame type, so it is 4.

When the apply of the client message fails, or no app is active after step 2, the steps 3 and 4
are skipped. When the client message made an app active and the apply of the path message
fails, step 3 runs and step 4 is skipped. The steps 5 and 6 always run, with the state as it is.

Alternative: bytes of the input pick the frames of the loop from a list. Rejected: a state that
is built once needs no change to the frame checks.

### D6: `archive`: the target builds the text field archive and the Siri archive

Decided by the maintainer on 2026-12-29: the built archives go into the `archive` target, which
has the checks for them, and not into `companion`.

New function `check_built(data)`. The target calls it after its reads of today, which do not
change. It builds two binary plists in the form of a keyed archive, each with `$top` and
`$objects`, as a `ratv_codec::bplist::Value`, and encodes them. The first one goes through
`text_payloads`, and through `text_payload` with version 1 for the new check. The second one goes
into the `SiriStatus` event, as the target does today with the input as it is.

`$objects` starts with the text `$null` at index 0, as a real archive, and UIDs start at 1: the
reader takes UID 0 as "not set".

Input of `check_built`: one shape byte, then the picks, 2 bits for each member in the order
below, then the values in the same order. The picks are 5 bytes, read as a little-endian number,
the lowest bits first: the 13 members of the text field archive, then the 6 of the Siri archive.
A byte that is missing counts as 0.

| Bits of the shape | Use |
|---|---|
| 0 | Each member is of the right type: a pick then only says "behind a UID" (0 or 1) or "in place" (2 or 3) |
| 1 | `sessionUUID` is 16 input bytes; a byte that is missing counts as 0. Clear: a data field |
| 2 | `version` is 1, and no input bytes are read for it. Clear: 4 input bytes |
| 3 to 7 | Not used |

With bit 0 clear, the pick of a member is one of: 0 not there, 1 the right type behind a UID
that points into `$objects`, 2 the right type in place, 3 another type. The other type is an
integer, and a text for a member that is an integer. `$top`, `$objects` and `supportStatus` have
no UID form, because the readers do not resolve them: for them the UID form counts as the right
type in place. A text is a field; bytes that are not UTF-8 are replaced. An integer of 4 input
bytes is little-endian and not below 0.

- Text field archive, as `text_input::payload` reads it: `$top`, `$objects`, `sessionUUID`,
  `documentState` with `docSt` with `contextBeforeInput` and `contextAfterInput` (texts),
  `documentTraits` with `prompt`, `title` (texts) and `tiTraits` with `flags` and `version`
  (integers of 4 input bytes; `version` is 1 with bit 2 of the shape).
- Siri archive, as `assistant_enabled` reads it: `$top`, `$objects`, `root`,
  `SVDAssistantEnabledCapabilityBacking`,
  `primitivesMap_AssistantEnabledCapability::supportStatus` and `supportStatus` (an integer of one
  input byte, modulo 4).

New checks for the built read, with bit 0 of the shape:

- The payload of the text field archive, read from a `_tiStart` answer with version 1, has the
  UUID when bit 1 is set or the data field has 16 bytes, else none; the two texts; `prompt` as
  the title; and the secure value that follows from `flags` and `version` with the two masks of
  `text_input.rs` (`SECURE_V1` for version 1, `SECURE` for each other version).
- `Event::parse` of the event with the Siri archive gives `SiriStatus` with `enabled` true for 1
  and false for 2, and no event for 0 and 3.

Not built: the now playing archive and the MRP info dictionary, which the same target reads (see
"Non-Goals").

Alternative: the target writes the plist bytes itself. Rejected: the decoder has its own target
(`bplist`), which builds such bytes since the change `fuzz-reach`.

Alternative: no shape bit, and the checks run when each pick happens to be right. Rejected: 13
picks are all right in about 1 of 8000 inputs, so a short run would not prove the check.

### D7: Break checks prove the reach, 5 runs each

For each place below: a temporary `panic!`, the target built first, and then the proof of ADR
0050 with the command of `CONTRIBUTING.md` step 5. The places:

- `companion`: (a) where `app_details_response` gives an app with an image; (b) where
  `accounts_response` gives an account; (c) where `has_toggle_captions` gives false; (d) where
  `Event::parse` gives `SiriEndpoint`; (e) where a message has an error and a transaction id.
- `archive`: (a) inside the new check of the text field archive, where each member is there and
  of the right type and the UUID has 16 bytes; (b) inside the new check of the Siri archive,
  where the event is `SiriStatus`.
- `datastream`: (a) where a built payload of form 0 or 1 gives data; (b) where form 2 gives
  data; (c) where form 3 gives an error.
- `dns`: (a) in the device loop, for a complete device with a TXT value that a getter returns;
  (b) where `follow_up_queries` gives a query; (c) where `airplay_features` gives a value.
- `mrp`: (a) after the cut of a client that had more fields than the cut form; (b) the same for
  a player; (c) in `check_frames` with the built state, where an app is active after a frame
  that is a now playing message (`apply` gives `Ok(true)`).

Each target gets its own commit. The times of the 5 runs of each place go into the message of
that commit.

After the panics are removed, `cargo +nightly fuzz coverage` on one 60 s run gives the lines
reached. The lines of the table in "Context" must have a count above 0. A line with no count
region, or one that no kept input reaches, is proved with a break check instead. The `llvm-cov`
and `llvm-profdata` tools must have the LLVM version of the nightly compiler; on 2026-12-29 the
tools of the stable toolchain had it.

When a proof does not hold, or a line of the table has the count 0, the task stays open: the
built read is changed until the proof holds, or the work stops and the maintainer is asked. A
task is not made weaker without the maintainer.

The fuzz builds, the runs and the coverage builds go one at a time: they share one build folder.

## Risks / Trade-offs

Failure Mode Analysis (the change touches the checks of the wire parsers):

- [A built read hides a path that only input as it is reaches] → Each target keeps its reads of
  today. In `companion` and `datastream` they are behind a clear flag bit: about half of the
  inputs of `companion` use them, and about a quarter of the inputs of `datastream` are a raw
  payload (bits 3 and 4 clear). In `archive`, `dns` and `mrp` each input gets all reads.
- [The new reads find a real fault in the library] → That is the purpose. The fault is reported
  to the maintainer and fixed in its own change; this change does not weaken a check to make the
  run pass.
- [A target copies names of the format: content keys, archive keys, TXT keys, field numbers] → A
  change to a reader changes the target too. The coverage of the next change shows a copy that
  no longer fits. Field numbers are checked against `crates/ratv-mrp/src/generated.rs` when the
  target is written.
- [The built reads use the encoders of OPACK and of the plist, so a fault in an encoder can hide
  a form] → The decoders and encoders have their own targets. The readers get the decoded value.
- [A target gets slower: `archive`, `dns` and `mrp` do more work for each input] → The break
  checks run with the same 60 s, so they show when the speed is too low. The runs per second
  before and after go into the commit message.
- [A key table is long, so one entry is picked in few inputs] → The break checks name the deep
  places (the app with an image, the event of a request). A place that fails its proof gets a
  shorter way, for example a shape bit of its own.
- [Results on Linux differ from macOS, and the CI computer is slower] → The reach on Linux is not
  proved by this change. The 10 s of the proof give a margin.

## Migration Plan

Verification target: the five fuzz targets, with the break checks and the coverage run of D7. No
unit test changes, because no library code changes. The fuzz crate is checked with
`cargo fmt --manifest-path fuzz/Cargo.toml --check`, `tools/fmt-comments.sh --check` and
`cargo clippy --locked --manifest-path fuzz/Cargo.toml --all-targets`. Each of the five targets
runs 60 s with a new, empty folder and must pass. Feature sets: the fuzz crate has one.

The five targets are in five files. They share `chunks.rs` and `text_payload.rs`, which do not
change, so they can be done in parallel. Their builds and runs go one at a time.

The change `fuzz-break-check-runs` comes first.

Archive the change after it is on `main`.

## Open Questions

None that block the work.
