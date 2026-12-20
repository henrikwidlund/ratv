# Tasks

## 1. Code

- [x] 1.1 `ClientOptions::seek_skips_while_paused`, default true, in `crates/ratv/src/options.rs`; `Policy` keeps it
- [x] 1.2 `crates/ratv/src/paused_skips.rs`: `Chain`, the shared state, the skip target, the start at a seek, the end
- [x] 1.3 `AppleTv::skip` and `AppleTv::seek` use it; a failed seek ends the chain
- [x] 1.4 The key, touch and playback calls of the design end the chain
- [x] 1.5 Rustdoc of the option, `AppleTv::skip` and `AppleTv::seek`, with the note that the app can start playback

## 2. Tests

- [x] 2.1 Unit tests in `paused_skips.rs`: target, clamp, chain, window, time, item, end
- [x] 2.2 Fake MRP device tests in `crates/ratv/tests/mrp.rs`: paused skip seeks, three fast skips, a key or play call ends the chain, a failed seek ends it, option off, skip-only app
- [x] 2.3 Existing skip tests still pass
- [x] 2.4 Fuzz: no parser changes; no change

## 3. Docs, release notes and checks

- [x] 3.1 ADR 0038 and its row in `docs/adr/README.md`
- [x] 3.2 `CHANGELOG.md` entry
- [ ] 3.3 Run the verification lines of the project context
- [ ] 3.4 `npx -y @fission-ai/openspec@2.4.1 validate skip-while-paused-seeks --strict --no-interactive` passes
- [x] 3.5 Test with a real Apple TV: the uc-intg-appletv driver checked the same rule on tvOS 27.2.1 in the Apple TV app (one paused skip moved +10 s, three skips 200 ms apart moved +30 s); the driver runs this check again with this code
