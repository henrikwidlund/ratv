# ADR Review Manifest

## ADR Review Completed

- Date: 2026-12-24
- Reviewer: `@henrikwidlund`
- Change: apps-as-iphone-remote

## In-Force ADR Context Reviewed

- docs/adr/0002-protocol-crates-are-sans-io.md - the new messages and the reader are in `ratv-companion` and do no I/O; the request, the fallback and the kept launch form are in `ratv`.
- docs/adr/0004-bunatv-first-pyatv-second-the-device-decides.md - the requests come from the iOS code, the answer layout from a probe of a real Apple TV; device run A was done; device run B decides what is shipped.
- docs/adr/0005-data-from-the-device-is-untrusted-and-bounded.md - one `app_details` call reads one answer of at most one frame (1 MiB); every part of the answer has a rule and a typed error; the library keeps no app data. The frame limit is not raised (design.md D7).
- docs/adr/0006-parsers-are-fuzzed.md - the fuzz target `companion` calls the new reader and checks its result. No new target: the reader takes a decoded Companion message, as `apps_response`.
- docs/adr/0008-every-socket-operation-has-a-time-limit.md - `app_details` is one request and `launch_app` at most two, each with the limit `ClientOptions::timeout`.
- docs/adr/0014-apple-tv-picks-the-protocol-per-call.md - `app_details`, `apps` and `launch_app` are Companion only.
- docs/adr/0015-errors-are-typed.md - no new error variant; an answer that cannot be read is `InvalidField` with the name of the field.
- docs/adr/0018-scope-is-a-remote-control-with-a-display.md - apps are in scope; the icon is what a remote with a display shows for an app. Up Next, Top Shelf and playing a given item stay out.
- docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md - in device run A (2026-12-24) the maintainer saw an app icon in a saved image; the `image` field is shipped only if the icons are confirmed again in device run B; each part that fails in run B is not shipped.
- docs/adr/0024-the-library-reports-facts-hosts-own-display-policy.md - the image is given as the device sent it; `launch_app` reports what the device answers and adds no check of its own (design.md D7).
- docs/adr/0032-tests-wait-for-events-with-one-limit.md - the tests for a request that gets no answer mark their own limit as CONTRIBUTING.md asks; the other tests wait for events of the fake device.
- docs/adr/0036-personal-data-stays-out-of-logs-and-debug.md - `Debug` of `App` shows the length of the image only; no new log line.
- docs/adr/0037-performance-first-every-allocation-test-checks-the-effect.md - the app calls are not hot paths; the image is copied one time and does not keep the receive buffer; `dispatch_allocations` must still pass.
- docs/adr/0039-tvos-quirks-are-handled-only-with-device-evidence-reports-included.md - this change is not a quirk rule: it does not correct data from the device.
- docs/adr/0040-public-values-are-typed.md - `app_type` and `genre` stay raw numbers: the ADR allows that for a code of the device while its values are not known. `App` and `AppDetails` are non-exhaustive.
- docs/adr/0042-ratv-stays-a-generic-apple-tv-library.md - the fields are those of the device; nothing of one driver or remote is added.
- docs/adr/0044-companion-siri-follows-the-iphone-remote.md - the rule that this change follows for apps comes from this ADR and ADR 0045.
- docs/adr/0045-the-companion-connection-follows-the-iphone-remote.md - the decision behind this change. `app_details` and `launch_app` send what the iPhone remote sends; `launch_app` falls back for older tvOS versions; `apps` keeps a request that only ratv sends, which the ADR allows; the maintainer decided on 2026-12-24 to keep it (design.md D7).

## Repository-Level ADRs Created

- None: no major durable architectural decisions were introduced by this change. ADR 0045 covers it.

## Notes

- The maintainer decided three points on 2026-12-24 (design.md D7): one app per request, `apps` stays and `app_details(index)` is new, and `launch_app` returns `Ok` for an app that the device does not have. None of them needs a new ADR.
