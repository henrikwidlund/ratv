# Proposal

## Why

A remote that is built on ratv cannot show app icons: `apps` gives only the bundle id and the
name of each app. ratv also launches an app with another request than the iPhone remote.

A code read of iOS 27.3.1 (2026-12-24) shows what the iPhone remote sends, and a probe of an
Apple TV with tvOS 27.3 (2026-12-24) shows what the device answers:

- The iPhone asks for apps with four keys in the request, among them a start index and a
  count. The device then answers with a name, a PNG image, a type and a genre for each app,
  and with the number of apps. ratv sends the request with empty content and gets only names.
- The iPhone launches an app with the request `LaunchApp`. The device answers it and opens the
  app. ratv sends the legacy request `_launchApp`.

The maintainer's rule is to match the iPhone remote
([ADR 0045](../../../docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md)), and
the maintainer wants the app icon in the library.

The probe also showed a limit: a request for 16 apps closed the connection. Device run A
(`plan_probe.rs`) proved the cause: the answer was a frame of 1 390 601 bytes, larger than the largest frame that
ratv accepts (1 MiB). So the plan asks for one app per request. The maintainer decided the number of apps per request, the shape of
the public API and the result of a launch of an unknown app on 2026-12-24 (design.md D7).

## What Changes

Companion only. MRP does not change. Nothing breaks for callers.

- New call `app_details(index)` on `companion::Client` and `AppleTv`. It sends
  `FetchLaunchableApplicationsEvent` with the four keys of the iPhone and a count of 1, and
  returns the app at that index with its image, type and genre, and the number of apps of the
  device. A caller walks the indexes and decides which images it keeps.
- `App` gets three new optional fields: `image` (PNG, as the device sent it), `app_type` and
  `genre` (numbers of the device). `App` is non-exhaustive, so this does not break callers.
- `apps` does not change: it sends the request with empty content and returns the bundle id
  and the name of each app. The new fields are `None` there.
- `launch_app` sends `LaunchApp` with `BundleIDKey`. When the device has no handler for it, it
  sends `_launchApp` with `_bundleID`, as today. The device reports no error for an app that
  it does not have, so `launch_app` returns `Ok` then.
- `open_url` does not change.
- `Debug` of `App` shows the length of the image, not its bytes.
- New in `ratv-companion`: the messages `FetchAppDetails` and `LaunchAppById`, the reader
  `app_details_response` and the type `AppDetails`.

Bounds: one `app_details` call sends one request and reads one answer. The answer, and so the
image, is bounded by the frame limit of 1 MiB. The library keeps no app data.

Run A (tasks.md phase 2, done on 2026-12-24) walked all 27 apps of the device
one by one, two times, with the same app at each index and the same bundle ids as `apps`. The
largest answer was 190 980 bytes. It also showed that `_launchApp` reports an unknown app with
an error (design.md D5). Run C (`probe2.rs`,
2026-12-24) showed that the index that equals the
number of apps gives no app and the number of apps, so a walk can stop at either (design.md
R8).

Non-goals:

- A call that returns all apps with all images in one list (design.md D7).
- A check or a conversion of the image format.
- Names for the type and genre numbers. Their meaning is not known.
- A cache of the app list.
- The launch from a button of the iPhone remote and the launch of a URL. They use the legacy
  call of Rapport, which ratv already sends.
- The Up Next list, Top Shelf items and playing a given item.

Protocol messages: Companion `FetchLaunchableApplicationsEvent`, `LaunchApp` and `_launchApp`.

Sources: for the requests, a code read of iOS 27.3.1 (iPhone17,3, build 24C101: TVRemoteCore).
Only the iPhone side was read; the code of the device that answers was not read. For the
answers, a probe of an Apple TV with tvOS 27.3 on 2026-12-24. No capture of an iPhone exists.
The change must be tested on a real Apple TV with tvOS 27.3 or later. The fallback of
`launch_app` is for older tvOS versions; if no device with an older version is at hand, only
the fake device proves it, and the pull request says so.

No new dependencies. `ratv-companion` already depends on `bytes`.

## Capabilities

### New Capabilities

### Modified Capabilities

- `device-services`: the new call `app_details`; the new fields of `App`; `LaunchApp` with the
  fallback to `_launchApp`; the result of a launch of an unknown app.
- `apple-tv-handle`: `app_details` uses Companion only.
- `error-model`: `launch_app` can send two messages, so `is_not_sent` tells only about the
  second one when that one fails.
- `logging-and-privacy`: `Debug` of `App` shows the length of the image only.

## Impact

- Code: `crates/ratv-companion/src/message.rs` (messages, `App`, the reader),
  `crates/ratv/src/companion/client.rs` (`app_details`, `launch_app`, one value per
  connection), `crates/ratv/src/companion/mod.rs` (re-export of `AppDetails`),
  `crates/ratv/src/apple_tv.rs` (`app_details`).
- Tests: the unit tests in `message.rs`, `crates/ratv/tests/companion.rs`,
  `crates/ratv/tests/mrp.rs`, `crates/ratv/tests/support/companion_device.rs` (app answers and
  `LaunchApp`), `fuzz/fuzz_targets/companion.rs`.
- Examples: `crates/ratv/examples/companion.rs` (a command that walks the apps) and the probe
  `crates/ratv/examples/apps_probe.rs` (steps of run B).
- Existing test tools that this change uses and does not create: the probes
  `crates/ratv/examples/plan_probe.rs` (run A) and `crates/ratv/examples/probe2.rs` (run C),
  with their `[[example]]` entries in `crates/ratv/Cargo.toml`.
- Docs: rustdoc, `crates/ratv/README.md`, `CHANGELOG.md`.
- Callers: no compile break. `Debug` of `App` has new fields. `launch_app` of an unknown app
  returns `Ok` on a device that knows `LaunchApp`.
