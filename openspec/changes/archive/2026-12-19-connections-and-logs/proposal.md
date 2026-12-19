# Proposal

## Why

The library had no written specification when OpenSpec was adopted (ADR 0001). This change records
how the Companion and MRP connections behave and what the library logs, as the code does it at
commit `eb855fe`, so later changes can be checked against it. It adds no code.

## What Changes

- Records the Companion link: frames, encryption, connect steps, the session, silent timeouts,
  own messages and the event stream.
- Records the MRP link over AirPlay 2: the control, event and data connections, the connect steps,
  feedback, TEARDOWN, own messages and the message stream.
- Records the rules both clients share: time limits, the stall retry, the outbox, close and drop,
  the reason of a close, the identity sent to the device and TCP keepalive.
- Records what the library logs, its levels and spans, and what it never logs.
- Records the lasting decisions behind these as ADRs 0007 to 0013.

## Capabilities

### New Capabilities

- `companion-connection`: the Companion protocol link to the device.
- `mrp-connection`: the MRP link over the three AirPlay 2 connections.
- `connection-lifecycle`: connect, time limits, outbox, close and drop rules of both clients.
- `logging-and-privacy`: log levels, `session` spans, and the data that is never logged.

### Modified Capabilities

None.

## Impact

None (documentation only). Protocol messages named: Companion (`_systemInfo`, `_sessionStart`,
`_sessionStop`, `_interest`, the start fetches), AirPlay 2 RTSP (pair verify, SETUP, RECORD,
`POST /feedback`, TEARDOWN), MRP (`DEVICE_INFO_MESSAGE`, `SET_CONNECTION_STATE_MESSAGE`,
`CLIENT_UPDATES_CONFIG_MESSAGE`, `GET_KEYBOARD_SESSION_MESSAGE`) and HAP pair verify. The
`DEVICE_INFO` fields 59 to 61 are from tvOS 27.3. No new dependencies.
