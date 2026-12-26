# Design

## Context

See proposal.md for the reason. This file says what the iPhone remote sends for apps, what an
Apple TV answers, and how ratv gets the app icon and launches an app in the same way.

### Sources and evidence

Each fact below has an evidence level:

- `code`: read in the code of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore, TVRemoteUI).
  Only the iPhone side was read. The code of the device that answers was not read.
- `probe`: seen in a probe of an Apple TV with tvOS 27.3 on 2026-12-24. The probe tool is
  `crates/ratv/examples/apps_probe.rs`; it sends the requests with `Client::request` and writes
  each decoded answer to a results file that is not committed.
- `device (tvOS 27.3, 2026-12-24)`: seen in run A of the device check ("Device check"), on the
  same Apple TV (`_sv` "715.2"). The probe tool is `crates/ratv/examples/plan_probe.rs`; it
  used the library as it is and wrote a results file that is not committed. Run C, on
  2026-12-24 with the probe `crates/ratv/examples/probe2.rs`, asked the index that run A did
  not ask (R8).
- `device (tvOS 27.3, 2026-12-26)`: seen in run B of the device check, on the same Apple TV
  (Apple TV 4K, AppleTV18,1). The probe tool is `crates/ratv/examples/apps_probe.rs` with the
  argument `b`; it called the library of this change and wrote a results file that is not
  committed (R9 to R12).
- `source`: what the source of ratv does at commit `f59229f`.
- `not known`: not read and not seen.

No capture of an iPhone exists.

What the iPhone sends (`code`):

| # | Fact |
|---|------|
| C1 | The app list request is `FetchLaunchableApplicationsEvent` with four keys: `IncludeAppMetadataKey` true, `AppRangeStartingIndexKey` (the number as text), `AppRangeCountKey` (the number as text), `UsePNG` true. |
| C2 | The iPhone reads the answer with constants named `AppInfos`, `AppCountKey`, `LocalizedAppName`, `ImageKey`, `ApplicationTypeKey` and `ApplicationGenreKey`. |
| C3 | The start index and the count that the iPhone sends are `not known`: the method takes a range from its caller, which comes in over XPC, and the values were not read. |
| C4 | The iPhone launches an app from its API with the request `LaunchApp` and the key `BundleIDKey` (text). It does not send an empty id. |
| C5 | The launch from a button and the launch of a URL use the legacy call of Rapport (`_launchApp`; its keys are assumed). |

What the device answers (`probe`, tvOS 27.3, 27 apps installed):

| # | Request | Answer |
|---|---------|--------|
| P1 | the request with empty content | content: a dictionary of bundle id to name (text). 27 entries, 816 bytes, 5 ms |
| P2 | C1 with start 16, count 16 | content: `AppInfos` and `AppCountKey`. `AppInfos` is a dictionary of bundle id to a dictionary with `LocalizedAppName` (text), `ApplicationGenreKey` (integer), `ApplicationTypeKey` (integer) and `ImageKey` (data that starts with the PNG signature). 11 entries, the last 11 of 27. `AppCountKey` is the integer 27. 522 295 bytes, 335 ms |
| P3 | C1 with start 0, count 2, and then with start 0, count 1 | 2 entries (114 745 bytes, 49 ms) and 1 entry (92 250 bytes, 34 ms). The entry of the second answer is one of the two of the first. `AppCountKey` 27 in both |
| P4 | C1 with start 10000, count 16 | an empty `AppInfos` and `AppCountKey` 27. No error. 43 bytes, 5 ms |
| P5 | C1 with start 0, count 16 | no answer: the connection closed after 455 ms, and the request failed with `Error::Disconnected` |
| P6 | `LaunchApp` with `BundleIDKey` `com.apple.TVSettings` | content: an empty dictionary, after 5 ms. The Settings app opened on the screen |
| P7 | `LaunchApp` with a bundle id of no installed app | the same empty dictionary, after 6 ms. Nothing happened on the screen |

More facts from the same answers:

- P8: the 13 images seen are from 14 647 to 169 291 bytes. All 13 apps have the type 2. The
  genres seen are 3, 9, 10 and 17. What these numbers mean is `not known`.
- P9: the device follows the count (P3) and the start index (P2, P4).
- P10: `AppInfos` is a dictionary, so an answer with more than one entry does not say which
  entry has which index. An answer with one entry does.
- P11: in this probe no image was looked at by a person. Run A did so (R5).

What run A showed (`device (tvOS 27.3, 2026-12-24)`, 27 apps installed):

| # | Step | Result |
|---|------|--------|
| R1 | A1: C1 with start 0, count 16 | the connection closed after 101 ms, and the request failed with `Error::Disconnected`. `closed()` gave `Companion(FrameTooLarge(1390601))`: the answer was a frame of 1 390 601 bytes |
| R2 | A2: C1 with a count of 1 for each index from 0 to 26 | each answer had 1 entry, `AppCountKey` 27 and an image with the PNG signature. Answers from 14 787 to 190 980 bytes, 13 to 60 ms each, 1 915 474 bytes in all. Images from 14 647 to 190 834 bytes. The walk took 819 ms. The walk stopped at `AppCountKey`, so the index 27 was not asked |
| R3 | A3: the same walk again | the same bundle id at each index. 796 ms |
| R4 | A4: the request with empty content | the same 27 bundle ids as the walk: none only in one of the two |
| R5 | the maintainer opened one saved image | a PNG app icon of 500 x 300 pixels |
| R6 | A5: `_launchApp` with `_bundleID` `com.apple.TVSettings`, then with a bundle id of no installed app | the first: an empty dictionary after 1.09 s, and the Settings app opened. The second: an error answer with `_ec` 4, `_ed` "FBSOpenApplicationServiceErrorDomain", an empty `_c`, no `_em`, and `_eu` with `_ec` 4 and `_ed` "FBSOpenApplicationErrorDomain", after 10 ms. Nothing happened on the screen |

- R7: the types seen in R2 are 1 (11 apps) and 2 (16 apps). The genres seen are 0, 3, 9, 10
  and 17. What these numbers mean is `not known`.
- R8 (run C with `probe2.rs`, 2026-12-24, same device): C1 with start 0, count 1 gave 1 entry and
  `AppCountKey` 27 (92 250 bytes, 51 ms). Start 27, count 1 (the index that equals the number
  of apps) gave an empty `AppInfos` and `AppCountKey` 27 (43 bytes, 5 ms). Start 26, count 2
  (a range across the end) gave 1 entry and `AppCountKey` 27 (127 310 bytes, 63 ms). So an
  index at or past the end gives an empty `AppInfos` with `AppCountKey`, and a range across
  the end is cut at the end.

What run B showed (`device (tvOS 27.3, 2026-12-26)`, 27 apps installed, library calls):

| # | Step | Result |
|---|------|--------|
| R9 | a walk with `app_details` from index 0, then `apps` | 27 apps and `total` 27 in each answer; each app had an image with the PNG signature, from 14 647 to 190 834 bytes. Each answer took 12 to 73 ms, and the walk took 1.07 s. The types were 1 (11 apps) and 2 (16 apps), the genres 0, 3, 9, 10 and 17. `apps` gave 27 apps with the same bundle ids. The walk gave the apps in ascending order of the bundle id. The maintainer opened three saved images: each is an app icon |
| R10 | `launch_app` with `com.apple.TVSettings` | `Ok` after 10 ms, and the Settings app opened |
| R11 | `launch_app` with a bundle id of no installed app | `Ok` after 7 ms, and nothing opened |
| R12 | `open_url` with a URL of the Apple TV app | `Ok` after 877 ms, and the Apple TV app opened |

No device with a tvOS version below 27 was at hand (tasks.md 6.3). The fallback of `launch_app`
to `_launchApp` and the answer of an older tvOS version to `app_details` were tested only with
the fake device.

### Why the request for 16 apps failed

Proven by run A (R1): the answer was larger than the largest frame that ratv accepts. The
answer of 16 apps was a frame of 1 390 601 bytes, and the limit is 1 MiB (1 048 576 bytes).

What the source shows:

- The Companion client accepts frames of at most 1 MiB
  (`crates/ratv-companion/src/connection.rs:11`; the client uses the default,
  `crates/ratv/src/companion/client.rs:1364`). There is no client option for it.
- The limit is checked when the frame header has arrived
  (`crates/ratv-companion/src/connection.rs:116`). The background task then ends with the
  frame too large error (`client.rs:3485`), and ratv closes the connection.
- A request that waits for its answer then fails with `Error::Disconnected`
  (`client.rs:1960`): that is the error that the probe got (P5, R1). The real reason is in
  `closed()` and in a `debug` log line (`client.rs:3504`). Run A read `closed()`.

### Current State Analysis

Measured against commit `f59229f`. Short names: `message.rs` is
`crates/ratv-companion/src/message.rs`, `client.rs` is `crates/ratv/src/companion/client.rs`,
`apple_tv.rs` is `crates/ratv/src/apple_tv.rs`, `companion_device.rs` is
`crates/ratv/tests/support/companion_device.rs`.

Counts today: `apps` sends 1 request with empty content and reads the answer as bundle id to
name (`client.rs:2771`, `message.rs:577`, `message.rs:598`). `launch_app` sends 1 request,
`_launchApp` with `_bundleID` (`client.rs:2759`, `message.rs:561`). `App` has 2 fields
(`message.rs:590`). The fake device answers the app list with 1 fixed app
(`companion_device.rs:1703`), knows 1 launch request (`companion_device.rs:1708`) and panics for
a request that it does not know (`companion_device.rs:1885`), so it does not know `LaunchApp`.
There are 12 fuzz targets (`fuzz/Cargo.toml`); the target `companion` calls `apps_response`
(`fuzz/fuzz_targets/companion.rs:101`).

## Goals / Non-Goals

**Goals:**

- A caller can read the icon, the type and the genre of each app.
- The requests are those of the iPhone remote (C1, C4).
- No call can make the device send an answer above the frame limit with the data seen (P8).
- The library holds no app data, and one call reads at most one frame.
- Older tvOS versions keep working: `apps` does not change, and `launch_app` falls back.

**Non-Goals:**

- The non-goals of proposal.md.
- A change of what `open_url`, `apps`, `FetchApps`, `apps_response` or the enum `LaunchApp`
  send or read.
- An allocation test: the app calls are not hot paths.

## Decisions

The maintainer decided on 2026-12-24 to follow the iPhone remote for apps and to give `App` an
image, a type and a genre. On the same day the maintainer decided three more points: one app
per request, `apps` stays and `app_details(index)` is new, and `launch_app` returns `Ok` for
an app that the device does not have (D7).

### D1. `app_details(index)` reads one app per request

`app_details(index)` sends C1 with the index as the start and a count of 1, and reads the one
entry of `AppInfos`.

- Reason for one app per request: the answer then holds one image, so the frame limit bounds
  one image and not a page. The largest image seen is 190 834 bytes (R2), less than one fifth
  of the limit. A page of 16 failed because its frame was too large (P5, R1). A count of 1
  worked for every app of the device (R2). The count of the iPhone is not known (C3), so no
  page size is "the one of the iPhone".
- An answer with one entry also says which app is at that start index (P10). What decides the
  order of the device is not known.
- The index is not the position of the app in the result of `apps`: that answer is a dictionary,
  and the app at start index 0 was not its first entry (P1, P3). The bundle id of an index is
  known only from the answer. A caller that wants the icon of one known app walks the indexes
  until the bundle id matches; each step transfers one image. A caller that shows icons keeps
  its own map of bundle id to image.
- The time is close to that of a page: an answer takes about 5 ms plus the time for its bytes
  (P1 to P4: 34 ms for 92 kB, 335 ms for 522 kB). A walk of all 27 apps took 796 to 819 ms
  (R2, R3).
- The result is `AppDetails { app, total }`. `total` is `AppCountKey`. For an empty
  `AppInfos`, `app` is `None`. The device sends one for the index that equals the number of
  apps and for the start index 10000 (R8, P4).
- The same index gave the same app in two walks on one connection, and the walk gave the same
  bundle ids as `apps` (R3, R4).
- The library keeps nothing between two calls. When the device changes its app list between
  two calls, an index can give another app. A caller matches apps by bundle id.
- The number of requests is the caller's choice: one per call. A caller that walks all apps
  stops at `app` `None` or at `total`.

Errors and edge cases, each as the nearest call of today (`apps`, `client.rs:2771`):

- Every `u32` is a valid index. It is sent as decimal text.
- Call after `close`: `Error::Closed`, nothing sent (`client.rs:2275`).
- `AppleTv::app_details` without Companion: `Error::NotConnected(Protocol::Companion)`,
  nothing sent (`apple_tv.rs:742`).
- The device does not answer: `Error::NoAnswer` after `ClientOptions::timeout`; it counts as
  one silent timeout, as each request (`client.rs:1938`).
- Full outbox: `Error::QueueFull`, nothing sent (`client.rs:895`).
- An error answer of the device: that device error. No fallback to another request.
- Two calls at once: two requests, each with its own answer. No lock and no shared state.
- A dropped future: the request may still be sent (`client.rs:1901`); its answer is dropped.
- An answer above the frame limit: the connection closes, the call fails with
  `Error::Disconnected`, and `closed()` gives the frame too large error ("Why the request for
  16 apps failed").

### D2. The reader follows the answer of the probe

`app_details_response` reads the layout of P2 to P4. The checks run in the order of the table,
and the first one that fails gives the error. So an answer with two faults has one result, and
an answer in the form of P1, which has neither `AppInfos` nor `AppCountKey`, gives
`Error::InvalidField("AppInfos")`.

The last column says where the rule comes from. "seen": the probe shows this case. "ratv
choice": the probe does not show this case; the rule is a choice of this change.

| # | Part of the answer | Rule | From |
|---|--------------------|------|------|
| 1 | content | must be a dictionary, else `Error::InvalidField("_c")`, as `apps_response` (`message.rs:670`) | a dictionary: seen (P2). The error: ratv choice |
| 2 | `AppInfos` | must be a dictionary, else `Error::InvalidField("AppInfos")` | a dictionary: seen (P2, P4). The error: ratv choice |
| 3 | `AppInfos` with more than 1 entry | `Error::InvalidField("AppInfos")` | ratv choice. Seen is only that the device follows a count of 1 and of 2 (P3, R2) |
| 4 | the key of the entry | must be text (the bundle id), else `Error::InvalidField("AppInfos")`. An empty text is kept | text that is not empty: seen (P2, R2). The error and the empty text: ratv choice |
| 5 | the value of the entry | must be a dictionary, else `Error::InvalidField("AppInfos")` | a dictionary: seen (P2, R2). The error: ratv choice |
| 6 | `LocalizedAppName` | must be text, else `Error::InvalidField("LocalizedAppName")`. An empty text is kept | text that is not empty: seen in each of 13 entries (P2, P3). The error and the empty text: ratv choice |
| 7 | `AppCountKey` | must be an integer from 0 to `u32::MAX`, else `Error::InvalidField("AppCountKey")` | an integer: seen in every answer, also with an empty `AppInfos` (P2, P3, P4, R2). The error: ratv choice |
| 8 | `AppInfos` with 0 entries | `app` is `None` | seen for the index that equals the number of apps with a count of 1 (R8), and for the index 10000 with a count of 16 (P4) |
| 9 | `ImageKey` | data with at least 1 byte gives `image`. Missing, another type or no bytes: `None` | data of 14 647 bytes or more: seen in each of 27 entries (R2). `None`: ratv choice |
| 10 | `ApplicationTypeKey`, `ApplicationGenreKey` | an integer gives the field. Missing or another type: `None` | an integer: seen in each of 27 entries (R2, R7). `None`: ratv choice |
| 11 | other keys of the entry or of the content | ignored | ratv choice. No other key was seen |

- A wrong name is an error and not `app` `None`, because `None` means "past the end" to a
  caller that walks the apps.
- The reader does not check that the image is a PNG image and does not convert it.
- The reader never panics. Its work is bounded by the size of the answer, which is at most one
  frame.

### D3. `App` gets `image`, `app_type` and `genre`

`App` (`message.rs:590`) is non-exhaustive, so new fields do not break callers.

- `image: Option<Bytes>`: the bytes of `ImageKey`. They are copied out of the answer with one
  allocation, as the image of the now playing item
  (`crates/ratv-companion/src/now_playing.rs:149`). A slice of the answer would save the copy
  but would keep the receive buffer alive, which ADR 0037 names as a thing to avoid.
- `app_type: Option<i64>` and `genre: Option<i64>`: the numbers of the device. Their meaning is
  not known (P8, R7), so they stay raw numbers, which ADR 0040 allows for a code of the device
  while its values are not known. The rustdoc lists the values seen.
- `apps` and `apps_response` give `None` in all three: their answer has no such data (P1).
- `Debug` of `App` is written by hand and shows `image_len`, not the image bytes.
- `App` keeps `Clone`, `PartialEq` and `Eq`. A clone does not copy the image (`Bytes`).

### D4. `apps` does not change

`apps` keeps the request with empty content. It is small and fast (P1: 816 bytes, 5 ms), it
works on tvOS 27.3, and it is the form that ratv used on older tvOS versions. The iPhone remote does not
send this form (C1). It is kept as a message that only ratv sends, which ADR 0045 allows until
the maintainer decides about it. The maintainer decided to keep it (D7, Q2).

### D5. `launch_app` sends `LaunchApp`, with `_launchApp` as fallback

`launch_app` sends the request `LaunchApp` with `BundleIDKey` (C4, P6).

- An answer without an error gives `Ok`. The device answers so also for an app that it does
  not have (P7), so `Ok` means that the device took the request. The rustdoc says so, and that
  a caller can check the bundle id with `apps` first. The maintainer decided so (D7, Q3).
- `_launchApp` reports an unknown app on tvOS 27.3: it answers with `_ec` 4 and the domain
  "FBSOpenApplicationServiceErrorDomain" (R6). For an installed app it answers with an empty
  dictionary after about 1 s (R6); `LaunchApp` answers after 5 ms (P6). The rustdoc of
  `launch_app` states these facts.
- When the device answers with the missing handler error (`_ec` 58822, the answer of tvOS to a
  request that it does not know), the call sends `_launchApp` with `_bundleID` and returns the
  result of that request. The connection then uses only `_launchApp`. One flag per connection
  holds this; a call reads it one time, at its start. So after the fallback, an unknown app can
  give a device error, if the older tvOS answers `_launchApp` as tvOS 27.3 does (R6).
- Any other failure of `LaunchApp` is returned: another device error, `Error::NoAnswer`,
  `Error::SendTimeout`, `Error::QueueFull`, `Error::Closed`, `Error::Disconnected`. No
  `_launchApp` is sent then. After `Error::NoAnswer` and `Error::Disconnected` the request may
  have arrived.
- An empty bundle id is not checked: it is sent as given, as today (`client.rs:2759`).
- Call after `close`: `Error::Closed`. `AppleTv::launch_app` without Companion:
  `Error::NotConnected(Protocol::Companion)` (`apple_tv.rs:1811`).
- Two calls at once: both can send `LaunchApp` and then `_launchApp`. The flag is set two times
  to the same value.
- `open_url` does not change (`client.rs:2766`).
- Two names are close: the new struct `LaunchAppById` sends the request `LaunchApp`, and the
  enum `LaunchApp` of today (`message.rs:554`) sends `_launchApp`. The rustdoc of both names
  the other one and the request that each sends.

Not known: if a tvOS version exists that does not know `LaunchApp`. The fallback follows the
rule of ADR 0045 for older tvOS versions and is proven only with the fake device, unless a
device with an older tvOS version is at hand (tasks.md 6.3).

### D6. The fuzz target `companion` calls the new reader

No new fuzz target: `app_details_response` reads a decoded Companion message, as
`apps_response`, and the target `companion` already feeds such messages
(`fuzz/fuzz_targets/companion.rs:101`). For each result that is `Ok`, the target asserts:

- an `image` that is `Some` has at least 1 byte and at most the length of the payload;
- reading the same message again gives the same result.

### D7. The three choices of the maintainer

The maintainer decided these three points on 2026-12-24. Each list has the options that were
weighed; D1 to D5 build the chosen ones.

**Q1. How many apps does one request ask for?** Decided: A.

Facts: a request for 16 apps closed the connection, because its answer of 1 390 601 bytes was
above the frame limit of 1 MiB (P5, R1). 11 apps were 522 kB (P2). Images are from 15 kB to
191 kB (R2). The count that the
iPhone sends is not known (C3).

- **A. One app per request (chosen).** Pros: the frame limit bounds one image, with a
  wide margin for the images seen; each answer names the index of its app (P10); memory per
  request is one image; proven for a count of 2 and for a count of 1 at every index of the
  test device (P3, R2). Cons: one request per app (27 for the test device, about 0.8 s for
  all, R2); an icon above 1 MiB still closes the connection.
- **B. A fixed small page, for example 4.** Pros: fewer requests. Cons: four images of the
  largest size seen are 763 kB, with little margin; one page with larger icons closes the
  connection; the order inside a page is not given (P10).
- **C. A page of 16 and a higher frame limit for the Companion connection, up to the 16 MiB
  that the frame header can hold.** Pros: few requests. Cons: every frame of the device, not
  only app answers, can then make ratv hold up to 16 MiB, which weakens the bound of ADR 0005
  on small boards; a page of 16 is still not known to be what the iPhone sends.

**Q2. Which public API gives names, icons and the number of apps?** Decided: A.

Facts: the request with empty content gives 27 names in 816 bytes and 5 ms (P1). The request
of the iPhone gives names with images, about 47 kB per app (P2). The iPhone does not send the
request with empty content (C1).

- **A. `apps` stays as it is, and the new `app_details(index)` gives one app with its image,
  type and genre and the number of apps (chosen).** Pros: a caller that wants names pays
  nothing new; the library holds no images, the caller decides which it keeps; bounded memory
  and one allocation per image; no state, no limits to tune. Cons: `apps` keeps a request that
  only ratv sends; a caller that wants all icons writes a loop; an index is not a stable name
  of an app.
- **B. `apps` asks in the form of the iPhone and returns all apps with their images in one
  list.** Pros: one call, and no request that only ratv sends. Cons: each caller of `apps`
  waits about 0.8 s where it waited 5 ms, and gets about 1.9 MB for the test device (R2); the
  list needs limits (apps, bytes per image, bytes in all) and rules for what happens above
  them; a failure in the middle loses all.
- **C. As B, but `apps` drops the images, and a second call gives the image of one app.**
  Pros: one form on the wire. Cons: `apps` still transfers every image and throws it away.

**Q3. What does `launch_app` return for an app that the device does not have?** Decided: A.

Facts: the device answers `LaunchApp` with the same empty dictionary for an installed app and
for an unknown bundle id (P6, P7). On tvOS 27.3, `_launchApp` answers an unknown bundle id
with `_ec` 4 and the domain "FBSOpenApplicationServiceErrorDomain" (R6). The fake device
answers `_launchApp` for the bundle id "missing" in the same way (tasks.md 4.1).

- **A. `Ok`, as the device reports (chosen).** Pros: the form of the iPhone; one request;
  the library reports what the device says and adds nothing. Cons: a caller cannot tell a typo
  from a launch; `_launchApp` reports an unknown app (R6), and a caller loses that error.
- **B. `launch_app` asks for the app list first and fails with a new error when the bundle id
  is not in it.** Pros: a clear error. Cons: a second request for each launch; a new error
  variant; it is not known that every app that can be launched is in the list, so a launch
  that would work could fail.
- **C. `launch_app` keeps `_launchApp`, which reports an unknown app (R6).**
  Pros: the error of the device stays. Cons: a kept difference from the iPhone remote for the
  main launch call; the answer for an installed app comes after about 1 s and not 5 ms (R6,
  P6).

### Order

This change is number 6 of the changes that follow the iPhone remote. Changes 1 to 5 are
implemented and archived before it starts.

- This change modifies one living requirement: "Launch an app or open a URL" of
  `device-services`. No other change modifies it.
- All other deltas of this change are new requirements. The rule for `is_not_sent` is its own
  new requirement, so the requirement "is_not_sent covers only the failing message", which
  change 4 (`text-input-as-iphone-remote`) modifies, is not touched.
- The living requirement "Some calls use Companion only" of `apple-tv-handle` lists the calls
  that need Companion. Changes 3, 4 and 7 modify that list. This change does not: the rule for
  `app_details` is its own new requirement, so no fourth change has to be put on top of that
  text. The living list lacks `app_details` until a later change adds it.
- Change 1 (`companion-session-as-iphone-remote`) gives the fake device a helper that builds
  the missing handler answer of a real device (`_ec` 58822, `_ed` "RPErrorDomain", an empty
  `_c`, no `_em`). Task 4.1 uses that helper.

## Public API

`ratv::companion::Client` and `ratv::AppleTv`:

```rust
/// The app at `index` with its image, type and genre, and the number of apps.
pub async fn app_details(&self, index: u32) -> Result<AppDetails, Error>; // new
pub async fn apps(&self) -> Result<Vec<App>, Error>;                      // unchanged
pub async fn launch_app(&self, bundle_id: &str) -> Result<(), Error>;     // unchanged
```

`ratv_companion::message` (`App` is, and `AppDetails` will be, re-exported in
`ratv::companion`):

```rust
/// An installed app.
#[derive(Clone, PartialEq, Eq)] // `Debug` by hand: `image_len`, no image bytes
#[non_exhaustive]
pub struct App {
    pub bundle_id: String,
    pub name: String,
    pub image: Option<Bytes>,  // new: PNG as the device sent it
    pub app_type: Option<i64>, // new
    pub genre: Option<i64>,    // new
}

/// Answer of `app_details`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AppDetails {
    pub app: Option<App>, // `None`: no app at this index
    pub total: u32,       // number of apps of the device
}

/// `FetchLaunchableApplicationsEvent` for the one app at `index`, in the form of the iPhone.
#[derive(Debug, Clone, Copy)]
pub struct FetchAppDetails { pub index: u32 }

pub fn app_details_response(msg: &Message<'_>) -> Result<AppDetails, Error>;

/// Request `LaunchApp` with `BundleIDKey`. The enum `LaunchApp` sends `_launchApp`.
#[derive(Debug, Clone, Copy)]
pub struct LaunchAppById<'a>(pub &'a str);
```

Usage:

```rust
let mut index = 0;
loop {
    let details = tv.app_details(index).await?;
    let Some(app) = details.app else { break };
    if let Some(image) = &app.image {
        println!("{} {} ({} bytes)", app.bundle_id, app.name, image.len());
    }
    index += 1;
    if index >= details.total {
        break;
    }
}
```

`Debug` of an `App`:
`App { bundle_id: "com.example.app", name: "Example", image_len: Some(5000), app_type: Some(2), genre: Some(17) }`.

Not a breaking change: `App` is non-exhaustive, and all other items are new. `FetchAppDetails`
and `LaunchAppById` mirror the wire and are exhaustive, as the other message structs.

## Bounds

- `app_details`: 1 request and 1 answer per call, with the limit `ClientOptions::timeout`.
- The answer is at most one frame (1 MiB), so an image is below 1 MiB. A larger answer closes
  the connection (D1). There is no other image limit.
- The library keeps no app and no image after the call returns.
- `launch_app`: at most 2 requests, each with the limit `ClientOptions::timeout`.
- One flag per connection (the launch form).
- `apps`: as today, one answer of at most one frame.

## Hot paths

None. The app calls are not hot paths and get no allocation test. Allocations of one
`app_details` call: the decode of the answer (text and data are borrowed from it), the bundle
id, the name and one copy of the image. `launch_app` allocates as one request today, two with
the fallback. The message dispatch does not change; `dispatch_allocations` (`client.rs:3986`)
must still pass.

## Risks / Trade-offs

Failure Mode Analysis (parsers, the public API, the connection):

- [An app has an icon above 1 MiB, and `app_details` for it closes the connection] → Not seen:
  the largest of 27 is 190 834 bytes (R2). The rustdoc names it. A caller sees it in `closed()`
  (`is_too_large`) and can skip that index after a new connect. A higher limit was weighed and not
  chosen (D7, Q1).
- [The image bytes are not the icon of the app] → The maintainer opened one saved image of run
  A, and it is an app icon (R5). In run B the maintainer confirmed three more (R9).
- [An older tvOS version answers the request of C1 in the form of P1, without `AppInfos`] →
  `app_details` fails with a Companion error that names `AppInfos`. `apps` still works there.
  The rustdoc says so. Not known for any older version; no fallback is built for it.
- [The device sends more than one entry for a count of 1] → The call fails (D2). The answer is
  still at most one frame.
- [A caller walks the apps while the list changes and gets an app two times or misses one] →
  Named in the rustdoc; the caller matches by bundle id and can compare with `total`.
- [A caller takes `Ok` of `launch_app` as "the app opened"] → The rustdoc and `CHANGELOG.md`
  say what `Ok` means. The maintainer decided so (D7, Q3).
- [`LaunchApp` is refused with another error than 58822 on some tvOS version, and no fallback
  runs] → The caller gets that error. The rule is strict on purpose: only the answer that
  means "no handler" shows that the device does not know the request.
- [The image bytes show up in logs] → `Debug` of `App` shows the length only. With the feature
  `sensitive-logs`, the `trace` line of a received message holds the whole message, as today
  for the image of the now playing item; the feature is for tests and debugging.
- [A malformed answer makes the reader fail in a bad way or panic] → Every part has a rule
  (D2), each rule has a unit test, and the fuzz target calls the reader (D6).

Trade-off: the answer layout comes from one device with one tvOS version. A part that fails in
the device check is not shipped (ADR 0019).

## Migration Plan

Verification target: unit tests in `ratv-companion` (`message.rs`); tests against the fake
Companion device in `crates/ratv/tests/companion.rs` and `crates/ratv/tests/mrp.rs`; the fuzz
target `companion`; two runs with a real Apple TV. Built with the feature sets of the project
context; the code needs `companion`, and the test of a handle with MRP only needs `mrp`.

### Device check

The maintainer is asked before each run. Run A used the probe
`crates/ratv/examples/plan_probe.rs`, and run B uses `crates/ratv/examples/apps_probe.rs`. Each
is a guided script: it sends every request itself, logs each request with its time, asks the
maintainer what the screen shows where a person must look, and writes a results file. The
address of the device and the output folder are given on the command line. The output is not
committed.

Run A ran before library code, on 2026-12-24 (tvOS 27.3, with `RUST_LOG=ratv=debug`). Its
results are R1 to R7 in "Sources and evidence":

| Step | What the probe did | What it proves |
|------|--------------------|----------------|
| A1 | C1 with start 0, count 16, and the error of `closed()` after the failure | the cause of P5 is the frame limit (R1) |
| A2 | C1 with a count of 1 for each index from 0 until `AppCountKey`, with the size and the time of each answer, and each image saved to a file | one app per request works for every app of the device; the largest answer and the time of the walk (R2) |
| A3 | the same walk again | the same index gives the same app (R3) |
| A4 | the request with empty content | the walk gives the same bundle ids as `apps` (R4) |
| A5 | `_launchApp` with `_bundleID` of an installed app, then of no installed app | the legacy request reports an unknown app (R6), a fact for the docs |

The six rules of run A and their outcome:

1. If A1 shows a frame too large error, the cause is proven. Outcome: it showed one with the
   length 1 390 601 ("Why the request for 16 apps failed").
2. If A1 shows another cause or works, stop and ask the maintainer. Outcome: no stop; A1
   showed no other cause.
3. If A2 fails for an index or its largest answer is above 512 KiB (half of the frame limit),
   stop and ask the maintainer. Outcome: no stop; A2 worked for every index, and its largest
   answer is 190 980 bytes.
4. If the maintainer does not see icons in the saved images, stop and ask the maintainer.
   Outcome: no stop; the maintainer saw an app icon in the image that was opened (R5).
5. If A3 or A4 differ, write the counts into design.md. Outcome: nothing to write; A3 and A4
   gave no difference.
6. Write the answers of A5 into D5 and into the rustdoc of `launch_app`. Outcome: they are in
   D5 and in task 5.4. They change no decision.

Not proven by run A: the answer for the index that equals the number of apps with a count of
1 (D2, row 8). Run C (`probe2.rs`) proved it (R8).

Run B, the last check before the commit (tasks.md 6.2; tvOS 27.3 or later). The probe calls
the library:

- It walks all apps with `app_details`. The bundle ids and `total` are the bundle ids and the
  number of apps of `apps`, as in run A (R4). A difference: stop and ask the maintainer. It
  writes the number of apps with an image, the size of the largest image, the type and genre
  of each app and the time of the walk, and saves each image.
- The maintainer opens three saved images and confirms the icons.
- `launch_app` with an installed app: the app opens. With an id of no installed app: `Ok`, and
  nothing opens.
- `open_url`: still works.

Outcome of run B (2026-12-26, tvOS 27.3): every part passed (R9 to R12), so every part is
shipped.

If a part fails, that part is not shipped (ADR 0019), and design.md and the spec deltas say so.
The pull request names the Apple TV model and the tvOS version of each run, and says if the
fallback of `launch_app` was tested on a real device.

Rollback: revert the commit. No stored data changes.

## Open Questions

None.
