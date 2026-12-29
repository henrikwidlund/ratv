# Design

## Context

Current State Analysis at commit `7268a10`.

Measured on macOS on 2026-12-29: the built target run directly with a new, empty folder,
`-max_total_time=60 -max_len=16384`, one run for each target, then `cargo +nightly fuzz coverage`
on the kept inputs and `llvm-cov show`. "Never" means a line count of 0. Not checked: the same
runs on Linux, where the weekly job runs. One run for each target: the counts change from run to
run.

| Target | Runs in 60 s | Kept inputs | What the run never reached |
|---|---|---|---|
| `challenge` | 5329313 | 156 | `crates/ratv-airplay/src/rtsp.rs`: `Challenge::parse` after the check of the scheme (`:105` to `:156`, 54 of 61 counted lines of `:97` to `:175`), `quoted_end` (`:163`), and all of the answer: `password_hash`, `digest_response`, `Auth::sign`, `set_password` (89 of 89 counted lines of `:176` to `:330`; this range also holds code of the session that is not code of the challenge). So `answer::check` (`fuzz/fuzz_targets/answer.rs:11`) never gets a challenge. |
| `hap` | 4754 | 55 | `crates/ratv-hap/src/pair_setup.rs`: `handle_m6` from the signature on (`:230` to `:252`), `is_transient` (`:144`), `into_transient` (`:151`). `crates/ratv-hap/src/pair_verify.rs`: `handle_m2` after the check of the device id (`:75` to `:104`), `handle_m4` (`:116`). `crates/ratv-hap/src/srp.rs`: 5 of 129 counted lines (`:111`, `:115`, `:161`, `:191`, `:239`). |
| `archive` | 186602 | 446 | `crates/ratv-companion/src/now_playing.rs`: `apply` after the decode (`:112` to `:183`), and the helpers `field`, `string`, `bytes`, `number`, `set` (88 of 120 counted lines of `:105` to `:285`). `crates/ratv-mrp/src/player.rs`: `AdditionalMetadata::parse` after the decode (`:1780` to `:1802`), `copy_to` (`:1806`), `archived_entry` (`:1834`). `crates/ratv-companion/src/text_input.rs` is reached but for `:110`, which only a message with no `_tiD` reaches. |
| `mrp` | 610531 | 1852 | `crates/ratv-mrp/src/volume.rs`: 153 of 208 counted lines of `:86` to `:376`: all of `set_device` (`:132`), of `update_output_devices` (`:274`), of `same_outputs` (`:343`), and the bodies of each arm of `apply` (`:175` to `:218`). In the target the closures at `fuzz/fuzz_targets/mrp.rs:476` to `:517` never ran. `AdditionalMetadata` in `player.rs` never; it is covered by the `archive` target. |

Why the fuzzer does not get in:

- `challenge`: the value must start with `Digest` and a blank, and then hold `realm="..."` and
  `nonce="..."`. A short run does not find these words.
- `hap`, speed. Measured with one input, 200 runs each: mode with bit 2 set 33.5 ms for each run;
  mode 0 with a valid M2 (state 2, a salt, a public key) 18 ms; mode 0 with an empty M2 15 µs;
  mode 2 85 µs; mode 3 0.56 ms. So the SRP step is what is slow. With bit 2 the target runs it on
  both sides for each input (`fuzz/fuzz_targets/hap.rs:34` to `:40`), with fixed keys and a fixed
  random source, so each input computes the same values. The idea of the handover, a built M2,
  does not help: an M2 that is valid is found by the fuzzer, and it is the slow case.
- `hap`, reach. The signature of a device needs its secret key. In pair-verify the target uses
  credentials with a device key that has no known secret key (`hap.rs:82`), and in pair-setup an
  input would have to hold a valid signature.
- `archive`: the input must be a whole binary plist with `$top`, `$objects`, `root` and exact
  member names, and for the info dictionary two lists `NS.keys` and `NS.objects`.
- `mrp`: the volume checks need a device info frame with output devices, and then volume frames
  that name the same UID texts. The built reads of `f078e16` take most of the run time, so the
  read with a new state finds fewer such frames than before (31, 55 and 72 of 222 lines of
  `volume.rs` in three runs; the old target had 71, 72 and 74).

Also open from the change `fuzz-reach-more-targets`:

- `archive`, exact mode (`fuzz/fuzz_targets/archive.rs:423` to `:436`): `prompt` is compared,
  `title` is not, because the reader takes `title` only without `prompt`
  (`text_input.rs:149`). No member is built as UID 0, which the reader takes as "not set"
  (`crates/ratv-codec/src/bplist.rs:443`).
- `mrp`: the frame loop checks "another path, another version" (`mrp.rs:524`), not the other
  direction. No check applies a message two times. The fault that `78f190b` fixed (a tint color
  with NaN counted as a change on each update) was found by review, not by the target.

`opack` was measured on 2026-12-29 and needs nothing.

## Goals / Non-Goals

**Goals:**
- In a 60 s run with no stored corpus, each of the four targets reaches the code of the table
  above.
- An input of the `hap` target with bit 2 takes below 1 ms.
- The reach of each new check is proved as ADR 0050 says.

**Non-Goals:**
- A change to the protocol code of the library. The one library change is a test helper behind
  the feature `accessory` (D2).
- A change to the fuzz workflow, a dictionary or a stored corpus (ADR 0049).
- A faster SRP step. An input with a valid M2 in the modes 0 and 1 stays slow: the client must
  run the SRP step with the salt and the key of the input, and that is the code under test.
- The lines of `srp.rs` that are not reached: they need a public key that is 0 modulo the group
  prime, or a proof that fits.
- A proof on Linux.

## Decisions

### D1: The target builds the input, no dictionary and no seeds

ADR 0049, first and third decision. As in `fuzz-reach-more-targets`: a **field** is one length
byte `L` and then `L % 32` bytes, or fewer at the end of the input. At the end of the input a
field is empty, and a single byte that is missing counts as 0.

The layouts below are the plan. A break check can show that a layout is too hard for a short
run. Then the layout is changed and this file is changed with it.

### D2: `hap`: pair-setup runs one time, and the device makes real messages

Public API that the change adds, in `crates/ratv-hap/src/accessory.rs` (feature `accessory`):

```rust
/// Client state after M4 for the session key `key`, for tests: a test that
/// has the key of [`PairSetupServer::srp_key`] can skip the SRP step.
#[must_use]
pub fn verified(key: &SharedSecret, transient: bool) -> pair_setup::Verified;
```

```rust
let state = accessory::verified(&device.srp_key().unwrap(), false);
let (m5, state) = state.exchange(identity, &mut rng);
```

Not a breaking change. The function panics if `key` does not have the 64 bytes of an SRP session
key; the rustdoc says so. The fields of `pair_setup::Verified` stay private: `verified` calls
the constructor `Verified::new`, which is `pub(crate)` and exists only in a test build or with
the feature `accessory` (`crates/ratv-hap/src/pair_setup.rs`). Two unit tests: a client state
from `verified` with the key of the device reads the M6 of that device and gives its
credentials, and a state with another key fails; a key that does not have 64 bytes panics.

The target:

- One time for each process (`thread_local`), the target runs pair-setup with the device of the
  library up to M4, as it does today for each input, and keeps the device and the session key.
  It also runs pair-verify one time and keeps its shared secret, and it keeps the items of the
  real M6 and of the real pair-verify M2 (identifier, public key, signature).
- With bit 3 clear and bit 2 set: the client state comes from `verified` with the kept key, then
  `exchange`. Then as today: the input is the content of M6.
- New bit 3 of the mode: the device makes the message, so the client reads a valid signature.
  The low three bits select the mode:
  - 0 and 1: the client state comes from `verified` with the kept key and the transient flag of
    bit 0. `is_transient` must give that flag. A transient state ends with `into_transient`, the
    other with `exchange`.
  - 2: the credentials hold the long-term key of a `PairVerifyServer` of the library. The server
    handles M1 and gives the real M2. `handle_m2` must pass. The next input byte, if it is not
    0, changes one byte of M2: the byte is combined with XOR into the byte at the position that
    the 2 bytes after it give (little-endian, modulo the length). Then `handle_m2` must fail.
    If the byte is 0, the input after it is the M4 part.
  - 3: the target builds the content of the encrypted part of pair-verify M2 from the two items
    of the device, the identifier and the signature, and encrypts it. One pick byte holds 2
    bits for each item: 0 the value of the device, 1 a field of the input, 2 the value of the
    device with one byte changed (2 input bytes: position and XOR value), 3 the item is left
    out. Bit 4 of the pick byte changes one byte of the device key in the credentials of the
    client; its 2 input bytes come before the items. `handle_m2` must pass if each value is
    the one of the device, and fail if not. The input after the items is the M4 part.
  - 4 and 6: the device handles the M5 of the client and gives the real M6. `handle_m6` must
    give credentials with the id `device`, the long-term key of the device and the id `client`.
    The change byte of mode 2 applies in the same way; then `handle_m6` must fail.
  - 5 and 7: the target builds the content of the encrypted part of M6 from the three items of
    the device (identifier, public key, signature) with a pick byte as in mode 3. `handle_m6`
    must give the credentials if each value is the one of the device, and fail if not.
- The M4 part of the modes 2 and 3 starts with one byte. With its bit 0 set, M4 is the state
  item `06 01 04` and then the rest of the input; with bit 0 clear, M4 is the rest of the
  input. When `handle_m4` passes, its shared secret must be equal to the kept one.
- The modes with bit 3 clear do not change.

A break check changed the plan two times (D1). A changed byte of the real M6 did not give
`Error::BadSignature` in a short run, so the modes 3, 5 and 7 build the content from items.
A short run did not find the state item of M4, so the target builds it.

The top comment of the file says today that each run with bit 2 runs the SRP step on both sides.
It is changed with the code.

Alternative: `#[derive(Clone)]` on `pair_setup::Verified`, and the target keeps one state.
Rejected: it adds a way to copy key material to the API that each user gets. The helper is
behind the feature for tests.

Alternative: leave the speed and only add the real messages. Rejected: at 33 ms for each input
the new places would not be reached in 10 s.

### D3: `challenge`: the target builds a header value

New function `built(data) -> String`. The checks of today move to `check(value)`, which says
whether the value was skipped, was no challenge, or was answered; for an answer it returns the
request. For this, `answer::check` (`fuzz/fuzz_targets/answer.rs`, shared with the `http`
target) returns the request with the answer. The target calls `check` with the input as it is,
as today, and with `built(data)`. A built value with a line break, or one that is too long, is
skipped as today.

Input of the second read:

| Bytes | Use |
|---|---|
| 0 | Shape |
| 1 | Number of parameters `n`, modulo 8 |
| fields, only with bit 1 | Realm, nonce |
| rest | `n` parameters. A parameter is a name byte and a field. |

| Bits of the shape | Use |
|---|---|
| 0 | The scheme is `Digest`. Clear: a text field |
| 1 | Exact: `realm` and `nonce` come first, each quoted. Each byte of the realm, of the nonce and of a value is mapped to printable ASCII without `"` and `\`, and for a value that is not quoted also without `,`: `b' ' + b % 95`, then `"` becomes `'`, `\` becomes `/` and `,` becomes `;`. The name of a parameter is `algorithm`, `stale` or `domain` (the index modulo 3), and the value of `algorithm` is `MD5`, with no field read for it |
| 2 | The blank after the scheme is a tab |
| 3 | The scheme is in upper case, also a scheme from a field |
| 4 | No `,` and no blank come after the last part of the value, as in the header of a device |
| 5 to 7 | Not used |

The name byte of a parameter:

| Bits | Use |
|---|---|
| 0 to 2 | Index into the table `realm`, `nonce`, `qop`, `opaque`, `algorithm`, `stale`, `domain`; 7 means a text field as the name |
| 3 | The name is in upper case |
| 4 | The value is quoted |
| 5 | The value is `MD5`, and no field is read |
| 6 | A blank comes before and after `=` |
| 7 | The parameter ends with `,` and no blank. Clear: `, ` |

A value is a text field; bytes that are not UTF-8 are replaced. Without the exact bit a quoted
value is written as it is, so the input can hold a `"` or a `\`. The field of a name (index 7)
comes before the field of its value.

The values of the exact form are mapped, because a value as it is can end the challenge: a `"`
or a `\` changes where a quoted value ends, and a `,` in a value that is not quoted starts a
new parameter, for example `qop`.

New check, with bits 0 and 1 (`check_exact`): `Challenge::parse` gives a challenge, and the
`Authorization` header of the answer starts with `Digest username="AirPlay", realm="`, the
realm, `", nonce="`, the nonce and `"`. The check takes the realm and the nonce from the built
value: they are its first two quoted texts. A realm or a nonce is at most 31 bytes, so the
limit of 256 bytes is not reached; the unit tests cover it.

### D4: `archive`: the now playing archive, the info dictionary, `title` and UID 0

The checks of the now playing event (`fuzz/fuzz_targets/archive.rs:452` to `:488`) move to
`check_now_playing(data) -> Option<NowPlaying>`, which gives no value for an event that cannot
be read. `mrp_info(data, own_numbers, own_texts)` returns the now playing value of its first
read; with a flag set, the MRP item has values of its own (season 3 and episode 2, or the text
`x` for the episode title, the genre and the rating). New function `check_media(data)`, called
after `check_built`. It builds two keyed archives as a `ratv_codec::bplist::Value`, with `$null`
at index 0, and encodes them. It uses `Pick`, `dict`, `take` and `field` of the target.

Input of `check_media`:

| Bytes | Use |
|---|---|
| 0 | Shape |
| 1 to 6 | The picks, 2 bits for each member, as in `check_built`: the 14 members of the now playing archive, then the 9 of the info dictionary |
| rest | The values: `playbackState` (one byte), then a field for each of `playerIdentifier`, `imageData`, `title`, `bundleID`, the episode title, the genre and the rating, then the season and the episode (4 bytes each, little-endian), then `playbackRate`, then `duration`, `timeOffset` and `timestamp` (the bits of a real, 8 bytes each, little-endian) |

| Bits of the shape | Use |
|---|---|
| 0 | Exact: each member is there and of the right type |
| 1 | `playbackRate` is an integer of one signed input byte. Clear: a real of 8 input bytes |
| 2 | `playerIdentifier` is a dictionary with `NS.string` |
| 3 | `imageData` is a dictionary with `NS.data` |
| 4 | A season or an episode is its decimal text. Clear: an integer |
| 5 | The value of `captionsEnabled` |
| 6 | The MRP item has a season and an episode of its own |
| 7 | The MRP item has an episode title, a genre and a rating of its own |

- Now playing archive, as `NowPlaying::apply` reads it. Members in the order of the picks:
  `$top`, `$objects`, `root`, `playbackState`, `playbackRate`, `captionsEnabled`,
  `playerIdentifier`, `imageData`, `metadata`, `title`, `bundleID`, `duration`, `timeOffset`,
  `timestamp`.
- Info dictionary, as `AdditionalMetadata::parse` reads it: `$top`, `$objects`, `root` as a
  dictionary with `NS.keys` and `NS.objects`, the key `TVRAdditionalMetadata`, and under it a
  dictionary of the same form with the five keys of `player.rs:1797` to `:1801`. A pick of 0
  leaves the key out of both lists, and a pick of 1 puts the key and the value behind a UID.
- A value inside `NS.string` or `NS.data` is behind a UID when its member is. A pick of
  "another type" gives an integer, or a text for a member that is a number.

New checks with bit 0, the exact mode:

- The now playing value after the event has the state of the code, the rate as `f32` if it is
  finite, the captions flag, the player, the image, the title, the app, and each of the three
  times if it is finite.
- The MRP state after the item has the season and the episode if they fit in 32 bits, and each
  of the three texts if it is not empty. A value that the item has of its own is not checked
  here.

New checks for every input:

- A value that the MRP item has of its own is kept, also when the dictionary has another one.
- The series name is the title of the item or not set, and it is set only with an episode.
- After a now playing event that can be read, the target applies the event again with no
  `imageData`. The event is a change exactly when the state had an image and `metadata` is
  there. Then the image is gone, and no other value changes.

Text field archive, in `check_built`. The bits 3 to 5 of its shape, which are not used today,
make one change to the exact form. They count only with bit 0:

| Value | Change | Expected |
|---|---|---|
| 0 | None | As today |
| 1 | `prompt` is not there | The title is the value of `title` |
| 2 | `prompt` is UID 0 | The title is the value of `title` |
| 3 | `prompt` and `title` are UID 0 | No title |
| 4 | `sessionUUID` is UID 0 | No UUID |
| 5 | `contextBeforeInput` is UID 0 | The text before is empty |
| 6 | `tiTraits` is UID 0 | No secure value |
| 7 | `version` is UID 0 | The secure value uses the mask `SECURE_V1` |

Alternative: the two new archives in `check_built`, with more pick bytes. Rejected: a new
function with its own shape byte leaves the layout and the proofs of `check_built` as they are.

### D5: `mrp`: a repeat keeps the version, and the target builds volume frames

**Same path, same version.** In `check_frames`, after a frame that `state.apply` takes: when the
path bytes before and after are both there and equal, the version must be equal. Two paths that
are both missing are not compared: a path is also missing when it is above the size limit.

**Bit 6 of the shape of `check_built`: a client with all fields, applied two times.** The client
message gets these fields after the bundle id, each built by the target from input bytes that
come after the four fields of today: a process id and a user id (4 bytes each), a parent bundle
id, a display name and an icon URL (text fields; bytes that are not UTF-8 are replaced), one
entry of the bundle id list (a text field), and a tint color of four floats from the bits of 16
input bytes, so a NaN is in reach. The more client bytes come after them as today. In
`build_state`, after the first `SetNowPlayingPlayerMessage` was applied and before the step of
bit 2: with bit 6, the same message is applied again, and the version of the active player must
be the same as before. The step runs only when the first apply passed.

**Bit 7 of the shape: volume frames.** After the fields of bit 5 the target reads one byte `V`
and builds frames that come before the frames of the input (after the `SetStateMessage` of
bit 5):

| Bits of `V` | Use |
|---|---|
| 0 | The device leads the group |
| 1 | The device is a proxy group player |
| 2 | The device info has a device UID |
| 3 | The device info has a cluster id |
| 4 to 5 | Number of grouped devices, 0 to 3 |
| 6 to 7 | Number of volume frames, 0 to 3 |

A UID is one of four fixed texts, picked by 2 bits, so the frames name the same devices. One
input byte holds the picks of the device UID, the cluster id and the first grouped device; the
next grouped devices take the next index. After the device info frame, a text field is appended
to its message as it is, as the "more" fields of the path.

A volume frame is a kind byte and 5 more input bytes:

| Bits of the kind byte | Use |
|---|---|
| 0 to 2 | `VolumeDidChangeMessage`, `VolumeMutedDidChangeMessage`, `VolumeControlAvailabilityMessage`, `VolumeControlCapabilitiesDidChangeMessage`, `UpdateOutputDeviceMessage`, `GetVolumeControlCapabilitiesResultMessage`, `GetVolumeResultMessage`, `GetVolumeMutedResultMessage` |
| 3 to 4 | The UID of the message, or of its first output device |
| 5 | The message or its output device has the UID. The messages 2, 5, 6 and 7 have no UID field |
| 6 | `UpdateOutputDeviceMessage`: the devices are in the cluster aware list, and a second device with the same values and the next UID is added. The messages 3 and 5: the message has no capabilities |
| 7 | A second device info frame, built from the same `V` and pick byte, with the grouped devices in the other order and without the "more" field, comes after this frame |

The 5 bytes are a level as the bits of a float (4 bytes) and one byte with the muted flag (bit
0), the available flag (bit 1) and the capability flags (bits 2 to 7). A field is set in the
message where the message has it. The name of the device is a fixed text, and the name of a
grouped device is its UID. The field numbers are checked against
`crates/ratv-mrp/src/generated.rs` when the target is written.

The volume checks of the frame loop of `check_frames` run on the built frames. One check is
new: when the state says that there is no volume control, it has no level and no mute value.

The target writes a built frame straight into the output buffer, with the length of the body
computed first, so a built frame costs one buffer.

**The paths of `check_active`, also in the built read.** A break check at `check_active`, after
the active player is known, failed: 1 of 5 runs reached it. `check_active` passes only when the
whole input is a player path, and about 2 % of the kept inputs of a run are one; none had a
client with a bundle id. So the checks behind it (the path with the bundle id as the name of
the origin, and `check_long_paths`) are in a helper `check_more_paths`, and `build_state` also
calls it for the active player of its first messages, when bit 7 of the length byte of the
bundle id field is set. The length of a field is `L % 32`, so that bit is free; it does not
depend on a shape bit, so each shape gets the check. `check_active` stays as it is.

Speed: the handover measured that a check for each frame can make the target much slower. The
time of a fixed set of inputs (`-runs=200` over a kept folder) is measured before and after and
goes into the commit message.

### D6: Break checks prove the reach, 5 runs each

For each place below: a temporary `panic!`, the target built first, and then the proof of ADR
0050 with the command of `CONTRIBUTING.md` step 5. The places:

- `challenge`: (a) inside the new check, where the answer holds the realm and the nonce; (b)
  where a built value with the scheme `Digest` and the exact bit clear gives a challenge; (c)
  inside the new check, with bit 4 of the shape and one parameter or more; (d) the same, where
  the value does not end with `"`.
- `hap`: (a) where the real M6 gives credentials; (b) where an M6 with built content fails with
  `Error::BadSignature`; (c) where the real pair-verify M2 passes; (d) where a state of
  `verified` ends with `into_transient`; (e) where a built pair-verify M2 is accepted; (f)
  where a built M6 gives credentials; (g) where a built pair-verify M2 fails with
  `Error::BadSignature`; (h) after the compare of the shared secret, from mode 2 and from
  mode 3.
- `archive`: (a) inside the new check of the now playing archive, where the event had metadata
  and an image; (b) inside the new check of the info dictionary, where the season is set; (c)
  where the title is the value of `title` (shape value 1 or 2); (d) where `sessionUUID` is UID 0
  and the payload has no UUID; (e) where the second event takes the image away, with the exact
  bit clear.
- `mrp`: (a) inside the repeat check of bit 6, where the kept client has a tint color with a
  NaN; (b) in `check_frames`, where the path bytes are equal and there after a now playing
  message; (c) where the own output entry is first and has no volume; (d) at the compare
  with a new volume state, where the state has two or more output devices; (e) where a volume
  frame changed the level of an output device; (f) inside the new volume check, where the state
  had a level or a mute value before the frame; (g) in `check_long_paths` after its early
  returns, called from `build_state`.

One more proof for `mrp` (a), because the check exists to find this kind of fault: with the
compare of `merge_color` changed back to `==` for a test build, a 60 s run must fail at the
repeat check. The library file is restored after it, and `git diff` shows no change in it.

Each target gets its own commit; `mrp` gets two (the repeat checks, then the volume frames). The
helper of `ratv-hap` goes into the commit of the `hap` target, with the `CHANGELOG.md` entry.
The times of the 5 runs of each place, the lines reached and the runs per second before and
after go into the message of that commit.

After the panics are removed, `cargo +nightly fuzz coverage` on one 60 s run gives the lines
reached. The lines of the table in "Context" must have a count above 0, but for the lines that
"Non-Goals" names. A line with no count region, or one that no kept input reaches, is proved
with a break check instead. `--llvm-path` points to the tools of the stable toolchain.

When a proof does not hold, or a line of the table has the count 0, the task stays open: the
built read is changed until the proof holds, or the work stops and the maintainer is asked. A
task is not made weaker without the maintainer.

## Risks / Trade-offs

Failure Mode Analysis (the change touches the checks of the wire parsers and a test helper of
the pairing code):

- [A new check finds a real fault in the library, for example a path that stays the same while
  the version counts up] → That is the purpose. The fault is reported to the maintainer and
  fixed in its own change; this change does not weaken a check to make the run pass.
- [The check "same path, same version" is wrong for a case that is correct] → The check compares
  only two paths that are there. A case that fails is shown to the maintainer with its input
  before the check is made narrower.
- [`verified` gives a client state with no SRP step, so code could skip the PIN] → It is behind
  the feature `accessory`, which `ratv` does not turn on, next to the other test helpers. It
  needs the session key, which only the two sides of a real SRP step have.
- [The kept pair-setup state hides a fault that only shows with new keys] → The keys and the
  random source are fixed today too, so each input has the same values now. The modes 0 and 1
  still run the SRP step with values of the input.
- [A built read hides a path that only input as it is reaches] → Each target keeps its reads of
  today. In `hap` and `mrp` the new reads are behind shape bits that are not used today.
- [A target gets slower: `archive` and `mrp` do more work for each input] → The break checks
  run with the same 60 s, so they show when the speed is too low. The runs per second before
  and after go into the commit message.
- [A target copies names of the format: parameter names, archive keys, field numbers] → A change
  to a reader changes the target too. Field numbers are checked against `generated.rs` when the
  target is written.
- [Results on Linux differ from macOS, and the CI computer is slower] → The reach on Linux is
  not proved by this change. The 10 s of the proof give a margin.

Bounds: the change adds no queue, buffer or wait. A built value is limited by `-max_len=16384`
and by the fields of at most 31 bytes.

## Migration Plan

Verification target: the four fuzz targets, with the break checks and the coverage run of D6,
and one unit test in `ratv-hap` for `verified` (`cargo test --locked -p ratv-hap
--all-features`). The fuzz crate is checked with `cargo fmt --manifest-path fuzz/Cargo.toml
--check`, `tools/fmt-comments.sh --check` and `cargo clippy --locked --manifest-path
fuzz/Cargo.toml --all-targets`. Each of the four targets runs 60 s with a new, empty folder and
must pass. Feature sets: the fuzz crate has one; `ratv-hap` with and without `accessory`. The
library change also gets the full check set of CONTRIBUTING.md before the commit.

The four targets are in four files and share no code that changes, so they can be written in
parallel. Their fuzz builds share one build folder, so cargo runs them one after the other. The
built binary is copied out of the build folder before its runs, so a later build does not change
it. Runs of different targets may go at the same time. A proof that fails while other runs load
the computer is made again alone before the layout is changed.

Archive the change after it is on `main`.

## Open Questions

None that block the work.
