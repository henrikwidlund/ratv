# Proposal

## Why

The backfill records how the crates build, how a release is made and which checks every change
passes, as they exist at commit `eb855fe`. The OpenSpec checks in CI are recorded as they are
after the OpenSpec adoption. No code changes.

## What Changes

- Records the cargo features of `ratv`, the API each feature turns on, the protocol crates and
  their features, the platforms, the Rust edition and minimum Rust version, and the build
  profiles.
- Records the tag release workflow, the publish dry run on pull requests, the license files,
  the dependency license and source rules, the security audit, Dependabot, the lock file script
  and the security policy.
- Records the CI jobs, the lints, the per-feature checks, the generated code check, the coverage
  limit, the time limits, the weekly fuzz run and the fuzz targets, the allocation tests and
  benches, the wait rules of the tests, the log test, the fake devices and the SonarQube scope.
- Records seven ADRs: pure Rust with edition 2024 and MSRV 1.100 (0026), strict workspace lints
  (0027), dual license MIT or Apache-2.0 (0028), the bunatv license in `ratv-mrp` (0029), every
  feature set checked in CI (0030), releases from tags (0031), and tests that wait for events
  with one limit (0032).

## Capabilities

### New Capabilities

- `build-features-and-platforms`: the cargo features, the API each needs, the protocol crates,
  platforms, toolchain and build profiles.
- `release-and-licensing`: the release workflow, what each package ships, dependency rules,
  audit, lock file updates and the security policy.
- `quality-gates`: the checks every change passes and the test rules behind them.

### Modified Capabilities

None.

## Impact

None: documentation only. No protocol messages, no tvOS versions and no new dependencies are
involved.
