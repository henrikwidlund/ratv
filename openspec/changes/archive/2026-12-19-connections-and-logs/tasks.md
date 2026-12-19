# Tasks

The behavior exists at commit `eb855fe`. These tasks record it.

## 1. Specs

- [x] 1.1 Write `specs/companion-connection/spec.md` from `crates/ratv/src/companion/client.rs`, `crates/ratv/src/companion/io.rs` and `crates/ratv-companion/src/{connection,frame,message}.rs`; verified against `crates/ratv/tests/companion.rs`
- [x] 1.2 Write `specs/mrp-connection/spec.md` from `crates/ratv/src/mrp.rs`, `crates/ratv/src/airplay.rs`, `crates/ratv-airplay/src/*` and `crates/ratv-mrp/src/{envelope,messages,payloads}.rs`; verified against `crates/ratv/tests/mrp.rs`
- [x] 1.3 Write `specs/connection-lifecycle/spec.md` from `crates/ratv/src/{link,tcp,options,mac,rng}.rs` and the task loops of both clients; verified against the unit tests of these files and the close tests of both fake devices
- [x] 1.4 Write `specs/logging-and-privacy/spec.md` from `crates/ratv/src/log.rs`, `crates/ratv-mrp/src/dump.rs`, the `Debug` impls and the README "Logging"; verified against `crates/ratv/tests/logs.rs`

## 2. ADRs

- [x] 2.1 Write `docs/adr/0007-one-background-task-per-connection.md`
- [x] 2.2 Write `docs/adr/0008-every-socket-operation-has-a-time-limit.md`
- [x] 2.3 Write `docs/adr/0009-connections-close-cleanly-within-one-second.md`
- [x] 2.4 Write `docs/adr/0010-the-caller-owns-reconnects.md`
- [x] 2.5 Write `docs/adr/0011-logs-use-tracing-with-session-spans.md`
- [x] 2.6 Write `docs/adr/0012-personal-data-and-secrets-stay-out-of-logs.md`
- [x] 2.7 Write `docs/adr/0013-mrp-code-is-generated-and-committed.md`

## 3. Checks

- [x] 3.1 Run `npx -y @fission-ai/openspec@2.4.1 validate connections-and-logs --strict --no-interactive`; it passes
