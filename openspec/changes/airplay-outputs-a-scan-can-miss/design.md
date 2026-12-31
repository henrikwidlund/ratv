# Design

## Context

Current State Analysis, measured at commit `055ef42` (`main`). See proposal.md - Why for the
motivation.

- `crates/ratv/src/discovery.rs` (648 lines).
  - `run` (`:113`) sends a round at the start and then every `RESEND_INTERVAL` (`:27`, 1 s;
    `:154`).
  - `send_queries` (`:204`) sends the queries for the missing records when there are any, else the
    first query (`:212`). A device whose answer was lost has no missing record, so nothing asks for
    it while another device has incomplete records.
  - `unicast_answer` (`:267`) moves the next round to at most `FOLLOW_UP_GAP` (`:31`, 100 ms) from
    now while records are missing (`:277`). `Collector::is_complete` is also false when no service
    is known, so an answer that names no service moves it too.
- `crates/ratv-discovery/src/collector.rs` (1397 lines). `Device::output_uid` (`:195`) reads only
  AirPlay `psi`.
- pyatv 0.18 uses `psi`, else `pi` (`protocols/airplay/__init__.py`), and repeats its service
  queries each second.

## Goals / Non-Goals

**Goals:**

- A device whose first answer was lost is found, also when another device never completes.
- A speaker with only `pi` has an output UID.

**Non-Goals:**

- A longer default scan time. A client sets `ScanOptions::timeout`.
- An output UID for a device that has neither `psi` nor `pi`.

## Decisions

### D1: Each round of the 1 s interval sends the first query

`run` keeps the time of the next first query apart from the time of the next round. A round that
is due by the interval sends the first query, then the queries for the missing records.

Alternative: send the first query in every round, also in the early round. Rejected: a direct
target would get the first query again 100 ms after its answer.

### D2: An early round sends only the queries for missing records

When a round of the interval is due before the early round, it takes its place and sends the first
query too. An early round after an answer that names no service sends nothing. The first query goes
out again at the next round of the interval, 1 s after the one before. The maintainer agreed with this
in the review of pull request 34 (2026-12-29).

### D3: `pi` is the output UID only without `psi`

A device with `psi` keeps its UID. pyatv has used this order for a long time, so the maintainer
asked for no more device evidence (review of pull request 34, 2026-12-29).

Alternative: always use `pi`. Rejected: the output lists of the Apple TV name its own devices by
`psi`.

## Risks / Trade-offs

- [More queries on the network while records are missing] → One more query for each target and
  second, the same as in a scan with no missing records.
- [The Apple TV does not know a speaker by its `pi`] → The client gets a UID that the Apple TV does
  not take. Before, the client could not name the speaker at all.

Bounds: no new bound. The scan still ends at `ScanOptions::timeout`, and each follow-up query stays
at most 1200 bytes.

## Migration Plan

- Verification: the unit tests named in tasks.md, with all features and with each feature set of
  CI. The fuzz target `dns` already calls `output_uid`.
- Nothing to migrate.

## Open Questions

None.
