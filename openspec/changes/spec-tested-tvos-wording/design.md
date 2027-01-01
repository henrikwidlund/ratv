# Design

## Context

See `proposal.md` for the reason. Current State Analysis at commit `fb30963`:

- `openspec/specs/hap-pairing/spec.md:15-16`: "Credentials from Companion pairing SHALL be usable
  for Companion and for MRP connections on recent tvOS versions."
- `crates/ratv/README.md`, "Pair": "Credentials from Companion pairing work for Companion and MRP
  on the tested tvOS versions." The section "Tested devices and known limits" lists the versions.
- `docs/device-notes.md`, "Tested": on tvOS 27.3.1, Companion and MRP connected with the
  credentials of the Companion pairing.
- No other file outside the archived changes says "recent tvOS versions".

No public API changes, so there are no Rust signatures to show.

## Goals / Non-Goals

**Goals:**

- The spec uses the same words as the README and the rustdoc.

**Non-Goals:**

- A list of tvOS versions in the spec. The README and the device notes hold it.
- A change to code, tests or behavior.

## Decisions

1. **The words are "the tested tvOS versions".** They match the README, which lists the
   versions.
   Alternative: name the versions in the requirement. Rejected: each new tested version would
   need a spec change.
2. **The requirement is changed with `MODIFIED`.** No scenario title changes, so the block holds
   the full requirement, word for word except the changed words.

Bounds: none are added. Failure Mode Analysis: not needed, no risky surface is touched.

## Risks / Trade-offs

- None found.

## Migration Plan

None. Verification: the OpenSpec validate commands, and a search for "recent tvOS" outside the
archived changes with no match after the archive.

## Open Questions

None.
