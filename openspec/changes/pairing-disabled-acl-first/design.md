# Design

## Context

See `proposal.md` for the reason. Current State Analysis at commit `d7d96fd`:

- `Device::pairing_disabled` (`crates/ratv-discovery/src/collector.rs:261`) reads AirPlay `acl`
  (`0` or `1`) and bit `0x04` of Companion `rpFl`, and is true when one of the two is true
  (`:271` to `:275`). It has one unit test (`:774`) with 2 lines for values that do not agree.
- The fuzz target `fuzz/fuzz_targets/dns.rs` has the check `access` (`:389`), which builds a
  response with both values and compares the getter with the same rule (`:442` to `:447`).
- Three rustdoc places and the README name the getter and do not state the rule.
- Device facts, Apple TV 4K (AppleTV18,1), tvOS 27.3.1, 2026-12-30, one run of the probe
  `txt_change_probe`. The probe sent `Select` over Companion for each change, then ran a unicast
  scan of the address and a multicast scan in a loop, each with a new socket and a limit of
  1.5 s. The times are from `Select` to the start of the scan that first showed the value:

  | Change | `acl` | `rpFl` bit `0x04` |
  |---|---|---|
  | 1, to "Only People Sharing This Home" | 1.5 s | not at 1.5 s; there in the next scan, 12.6 s after `Select` |
  | 2, to "Everyone" | 1.6 s | 6.3 s |
  | 3, to "Only People Sharing This Home" | 10 ms (multicast scan), 1.5 s (unicast scan) | not at 1.5 s; there in the next scan, 9.1 s after `Select` |
  | 4, to "Everyone" | 1.5 s | 6.1 s |

  The unicast scan and the multicast scan showed the same values. The step between two scans of
  one kind was about 1.5 s, so a delay under 1.5 s is not resolved.
- Not checked: other models and tvOS versions; a device that sends `rpFl` and no `acl`; the
  delay behind an mDNS reflector or proxy; more than 4 changes.

## Goals / Non-Goals

**Goals:**

- The getter follows a change of the setting as fast as the faster TXT value.

**Non-Goals:**

- A way to read the two values apart. No host asked for it.
- A wait or a second scan inside the library.
- A change to `airplay_password_required`.

## Decisions

- **`acl` decides when it is `0` or `1`; `rpFl` is read only when `acl` has no known form.**
  Decided by the maintainer on 2026-12-30. On the test device `acl` was the first value to
  change in each of the 4 changes, in both directions.
  Alternative: keep "true when one of them says so". Rejected: the getter stays true for about
  6 s after the setting is turned off.
  Alternative: read only `acl`. Rejected: a device with only a Companion service, or a scan for
  only that service, would give no value.
- **The rustdoc names the two delays** with the tvOS version. It keeps the sentence that the
  result of pairing decides.
- **No ADR.** The change follows ADR 0039 and makes no new durable rule.

Public API, the signature stays:

```rust
impl Device {
    /// True when the settings of the device stop a new client from pairing.
    pub fn pairing_disabled(&self) -> Option<bool>;
}

// acl=0, rpFl=0x367A6: Some(true) at commit d7d96fd, Some(false) with this change.
```

Not a breaking change of the API. The result changes for one combination of values.

Bounds: none new.

## Risks / Trade-offs

Failure Mode Analysis:

- [A tvOS version where `rpFl` changes first] → The getter lags by the delay of `acl`. Not seen.
  The probe `txt_change_probe` measures it again.
- [`acl` is `0` while the setting is on] → The getter is false and the host starts the pairing;
  `Error::is_access_denied` then tells the cause. Not seen: `acl` was `1` in every scan with the
  setting on, from 1.5 s after the change.
- [A device with `rpFl` and an `acl` value of another form] → The getter reads `rpFl`, as at
  commit `d7d96fd`.
- [A host relied on "true when one of them says so"] → The result changes only for values that
  do not agree. The getter was added on 2026-12-30 and is in no release.
- [Public API] → No new item. One changed result.

## Migration Plan

Verification:

- Unit test `pairing_disabled_from_acl_and_rpfl` in `crates/ratv-discovery/src/collector.rs`:
  the line for `acl` `0` with bit `0x04` set expects false; the other lines stay.
- Fuzz: the check `access` in `fuzz/fuzz_targets/dns.rs` expects the AirPlay value when it is
  known, else the Companion value. The check is not new, so no new reach proof.
- No allocation test: the getter does not allocate.
- Feature sets: the default set and the CI feature loop.
- Test with a real Apple TV: the run of `txt_change_probe` named above gives the values that the
  rule is built on. The getter is pure code over TXT values, so no second run is needed.

Rollback: revert the commit.

## Open Questions

None.
