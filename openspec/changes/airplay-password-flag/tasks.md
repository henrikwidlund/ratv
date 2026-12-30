# Tasks

## 1. Getter (`ratv-discovery`)

- [x] 1.1 `txt::parse_flags` in `crates/ratv-discovery/src/txt.rs`: an optional `0x` or `0X`, then one or more hex digits that fit in 64 bits, and nothing else
- [x] 1.2 `Device::airplay_password_required` in `crates/ratv-discovery/src/collector.rs`, with rustdoc: what `None` means, and that the connect error decides
- [x] 1.3 Unit tests: `parse_flags` (with and without `0x`, `0X`, empty, only `0x`, a sign, a char that is not hex, a value of 64 bits and one that does not fit); the getter for each scenario of the spec delta (`0x18644`, `0x184c4`, no `flags`, `0x8z`, only RAOP `sf`)

## 2. Fuzz target, needs phase 1

- [x] 2.1 `fuzz/fuzz_targets/dns.rs`: `flags` in `TXT_KEYS`; the loop over the found devices calls `Device::airplay_password_required`
- [x] 2.2 The third read `flags` of design.md D3: it builds the response, and checks the result of the getter against the number of the input; the file comment names it
- [x] 2.3 Break checks of design.md D3, places (a) and (b), 5 runs each (ADR 0050); the panics are removed after them
- [x] 2.4 One 60 s run of the `dns` target with a new, empty folder passes

## 3. Docs and checks, needs phases 1 and 2

- [x] 3.1 `crates/ratv/README.md`: the password part names the getter
- [x] 3.2 `CHANGELOG.md` entry
- [x] 3.3 Run the verification lines of the project context
- [x] 3.4 `npx -y @fission-ai/openspec@2.4.1 validate airplay-password-flag --strict --no-interactive` passes
