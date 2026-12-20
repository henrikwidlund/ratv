# Tasks

## 1. Code

- [x] 1.1 Hand-written `Debug` for `Outbox` in `crates/ratv/src/companion/client.rs` and `crates/ratv/src/mrp.rs`: lengths, counts and flags
- [x] 1.2 Hand-written `Debug` for `Account` and `TextSession`: field lengths only

## 2. Tests

- [x] 2.1 `outbox_debug_shows_no_content` in both client files: `Debug` of `Shared` with bytes in the outbox shows `buf_len` and not the bytes; fails without 1.1
- [x] 2.2 `account_debug_shows_lengths_only` and `session_debug_shows_lengths_only`; fail without 1.2
- [x] 2.3 Fuzz: no parser changes; no change

## 3. Docs, release notes and checks

- [x] 3.1 ADR 0036 supersedes ADR 0012; ADR index updated
- [x] 3.2 `README.md` "Logging" and `CHANGELOG.md` entries
- [x] 3.3 Run the verification lines of the project context
- [x] 3.4 `npx -y @fission-ai/openspec@2.4.1 validate debug-privacy --strict --no-interactive` passes
- [ ] 3.5 At archive: the Purpose of `openspec/specs/logging-and-privacy/spec.md` says that personal data stays out of logs and `Debug` output
