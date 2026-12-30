# Tasks

## 1. Getter (`ratv-discovery`)

- [x] 1.1 `Device::pairing_disabled` in `crates/ratv-discovery/src/collector.rs`, with rustdoc: the setting, what `None` means, and that the result of pairing decides
- [x] 1.2 The doc comment of `txt::parse_flags` names `rpFl` too
- [x] 1.3 Unit test for each scenario of the spec delta, and for `rpFl` values that are not hex

## 2. Fuzz target, needs phase 1

- [x] 2.1 `fuzz/fuzz_targets/dns.rs`: `acl` and `rpFl` in `TXT_KEYS`; the loop over the found devices calls `Device::pairing_disabled`
- [x] 2.2 The fourth read `access` of design.md D3; the file comment names it
- [x] 2.3 Break checks of design.md D3, places (a), (b) and (c), 5 runs each (ADR 0050); the panics are removed after them
- [x] 2.4 One 60 s run of the `dns` target with a new, empty folder passes

## 3. Device probe and docs, needs phase 1

- [x] 3.1 `crates/ratv/examples/pairing_disabled_probe.rs` and its entry in `crates/ratv/Cargo.toml` (design.md D4)
- [x] 3.2 The maintainer runs the probe with "Only People Sharing This Home" on; the results go into design.md (Open Questions) and decide the wording of 3.3
- [x] 3.3 `crates/ratv/README.md`: the Apple TV setup part and the Pair part name the setting and the getter; the tested part names the run
- [x] 3.4 `CHANGELOG.md` entry
- [x] 3.5 The rustdoc of `ratv::pair` names the setting and the getter

## 4. Checks, needs phases 1 to 3

- [x] 4.1 Run the verification lines of the project context
- [x] 4.2 `npx -y @fission-ai/openspec@2.4.1 validate pairing-disabled-flag --strict --no-interactive` passes
