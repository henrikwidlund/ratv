# ADR 0020 — Playback follows the app's command list

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0014](0014-apple-tv-picks-the-protocol-per-call.md), [ADR 0015](0015-errors-are-typed.md), `playback-control`, [change](../../openspec/changes/archive/2026-12-19-remote-control/), [crates/ratv/README.md](../../crates/ratv/README.md) ("Notes about apps"), [crates/ratv/src/options.rs](../../crates/ratv/src/options.rs), [crates/ratv/src/apple_tv.rs](../../crates/ratv/src/apple_tv.rs), `333b930`, `b5dcefd`, `12c7d45`, `af64a2b`, `52848ee`, `b36d166`, `71e026d` |

## Context

Over MRP, the app that plays sends the list of commands it supports, with options such as the
playback rates and the skip intervals. Apps differ a lot in how they handle commands
(README "Notes about apps"):

- Disney+ lists fast forward and rewind, but does not stop when asked: it continues, or goes back
  to the start position. HBO Max and Netflix do not list them. Skip works in all three.
- Some apps list `ChangePlaybackRate` without rates, or with scan rates only. Apple Podcasts then
  skips to the next episode, and the Apple TV app changes its scan speed.
- Right after the MRP connect, the list has not arrived yet, and apps may ignore commands sent
  before it (`ClientOptions::state_wait`).

## Decision

**`AppleTv` playback calls check the app's MRP command list before they send.**

1. When the app lists the command, or the list is not known, the MRP command is sent. When the
   list lacks it, the call uses another way to do the same: the Companion media control, a key
   press, a seek in place of a skip or a chapter command, a skip in place of fast forward or
   rewind, or `pause` in place of `stop`. Commit `333b930` adds the list check, the Companion
   media control and key press, the seek in place of a skip, the skip in place of fast forward or
   rewind, and `pause` in place of `stop`. Chapter calls send the command only when the app
   lists it, else they seek (see `playback-control`).
2. Calls whose effect has no other way fail with `Error::NotListed` and send nothing: shuffle,
   repeat and their cycles when the app sent a list without the command, and every playback rate
   that the app does not list, also without a list (1.0 is accepted when the app lists another
   normal speed). Commit `af64a2b` adds the check for shuffle, repeat and their cycles, commit
   `b5dcefd` the check for rates, and commit `12c7d45` the error `NotListed` for both.
3. Apps in `ClientOptions::skip_only_apps` (default Disney+) skip instead of fast forward and
   rewind when they list skip (rule in commit `333b930`, option in commit `af64a2b`).
4. Right after the MRP connect, the calls first wait for the list, at most `state_wait`
   (default 1 s) counted from the end of the MRP connect (wait in `333b930`, option in `af64a2b`,
   counted from the MRP connect since `52848ee`). `AppleTv::wait_for_state` lets a caller wait in
   the same way before it checks the list itself (commit `b36d166`).
5. When the list is not known and the app answers an MRP command with handler status 404, the
   call uses the Companion media control, or for `play_pause` the `PlayPause` key (commit
   `333b930` for the shared playback path, commit `71e026d` adds this to `play_pause` and
   `skip`).

Reason: README "Notes about apps" says that apps decide how they handle commands, and gives the
cases in Context: Disney+ lists fast forward and rewind but does not stop, and apps that list
`ChangePlaybackRate` without rates or with scan rates only skip or change the scan speed. The
docs of `ClientOptions::state_wait` (`crates/ratv/src/options.rs`) say that apps may ignore
commands sent before the list arrives. `12c7d45` gives the reason for a separate error: callers
must tell a command that the app lacks from a value that is not valid. `b36d166` gives the reason
for the public wait: a check and a call right after the connect could otherwise use different
lists. The code comment in `AppleTv::playback` (`crates/ratv/src/apple_tv.rs`) gives the reason
for item 5: right after the connect, the command list may not be known yet.

Reason for item 1: device tests showed that a command that the app does not list can fail, do
nothing, or do something else. HBO Max and Netflix do not list fast forward and rewind; MRP answers
with an error and Companion does nothing, while a skip works. The maintainer (2026-12-02): "i'm
quite sure it depends on the app". So another way to do the same is safer.

Reason for the rate check in item 2: the maintainer chose on 2026-11-24 to refuse unlisted rates
("Safer for callers") over a doc note, after `set_playback_rate(1.5)` made the Apple TV app scan at
8x. In Podcasts, a rate that the app does not list skips to the next episode.

## Consequences

- A caller should check `NowPlaying::supports` before it shows a control, and show speeds only
  from `NowPlaying::playback_speeds`.
- A new app whose fast forward or rewind does not work as expected is handled by its command list
  first; if that is not enough, it is added to `skip_only_apps` by the caller or in the default.
- The first playback call after a connect can take up to `state_wait` longer.
- MRP-only calls such as seek, stop and the language calls need MRP; Companion has no such
  commands.
