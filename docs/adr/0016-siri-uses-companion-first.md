# ADR 0016 — Siri uses Companion first, as the iPhone remote does

|                |                                                                     |
| -------------- | ------------------------------------------------------------------- |
| **Status**     | Accepted                                                            |
| **Supersedes** | — (none)                                                            |
| **Date**       | 2026-12-19                                                          |
| **Deciders**   | `@henrikwidlund`                                                    |
| **Related**    | [ADR 0014](0014-apple-tv-picks-the-protocol-per-call.md), `siri-voice-input`, [change](../../openspec/changes/archive/2026-12-19-apple-tv-handle-and-siri/), `42ed0d8`, `3c75806`, `5e1cc2a`, `5a5e6bb`, `77b42ff`, `22bfecc`, PR #5, PR #6 |

## Context

The library can send voice to Siri over two protocols. Over MRP it registers a voice input
device, holds the Siri button and sends voice input messages. Over Companion it sends
`_siriStart`, audio events and `_siriStop`, as the iPhone remote does.

The first version used MRP only (`42ed0d8`). On 2026-11-08, optional real-time pacing of the MRP
audio and a delay before the release were added (`3c75806`). Later that day, Siri over Companion
came with PR #5 (`5e1cc2a`, "Use Companion for Siri, as the iPhone remote does, with MRP as
fallback"). About 40 minutes after that, the pacing and the release delay were removed
(`5a5e6bb`). Siri over Companion was tested on tvOS 27.2.1 (README "Tested").

Later the cause was found: tvOS 27.2 and 27.2.1 record MRP voice audio but drop it, and
tvOS 27.3 hears it again (`22bfecc`). tvOS 26.6.1 also hears it (README "Notes about the Apple TV").

## Decision

**`AppleTv::start_siri` uses Companion when it is open, and MRP only when Companion is not
open.** Both protocols stay available: a caller can choose with
`companion::Client::start_siri` or `mrp::Client::start_siri`.

Reason: Siri over Companion works "as the iPhone remote does" (`5e1cc2a`, PR #5), and it was tested
on tvOS 27.2.1 (README "Tested"). MRP voice input did not work on the tvOS 27 versions tested then:
the pacing and the release delay "did not help on tvOS 27" (`5a5e6bb`). `22bfecc` gives the cause on
tvOS 27.2 and 27.2.1.

Reason for the link between PR #5 and `5a5e6bb`: a maintainer note of 2026-11-08 says that a user
with an AppleTV14,1 on tvOS 27 got "trouble hearing you" over MRP voice input, while the Siri of the
iPhone remote worked; the iPhone uses Companion. So PR #5 (`5e1cc2a`) moved Siri to Companion first.
Audio level, timing (the pacing and a 250 ms release delay) and the HomeKit remote were ruled out
for MRP, so the pacing and the release delay were removed in `5a5e6bb`.

Reason (reconstructed) for Companion first after tvOS 27.3: MRP Siri still does not work on
tvOS 27.2 and 27.2.1, and Companion is the protocol the iPhone remote uses.

**Companion fails early when Siri is off** (PR #6): `start_siri` fails with
`Error::SiriDisabled` and does not try MRP.

Reason (reconstructed) for no MRP try after `SiriDisabled`: the setting is a device setting, and
the rustdoc of `mrp::Client::start_siri` says: "The device does not record when Siri is off in its
settings." MRP would not record and would end with `Error::SiriNotRecording`. The commit of PR #6
(`77b42ff`) has no message body.

## Consequences

- Siri over Companion works on the tvOS versions where it was tested (README "Tested").
- The MRP path stays, so a caller with only MRP still has Siri on tvOS versions that hear it.
  The rustdoc of `Siri::Mrp` names the versions that hear MRP Siri audio and those that do not.
  The rustdoc of `mrp::Client::start_siri` names only the versions that do not.
- The two paths differ in details that callers see: only Companion reports `ended` and answers
  the device endpoint, and only MRP keeps audio until the device records
  (`Error::SiriNotRecording`).
- If a later tvOS version breaks Siri over Companion, the order needs a new ADR.
