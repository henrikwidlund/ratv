# Tasks

The behavior exists at commit `eb855fe`. These tasks record it.

## 1. Specs

- [x] 1.1 Write `specs/keys-and-touch/spec.md` from `crates/ratv/src/apple_tv.rs` (keys), `crates/ratv/src/touch.rs`, `crates/ratv-mrp/src/hid.rs` and the button and touch calls in `crates/ratv/src/companion/client.rs` and `crates/ratv/src/mrp.rs`; verify each requirement against the code and the tests named in design.md
- [x] 1.2 Write `specs/playback-control/spec.md` from `crates/ratv/src/apple_tv.rs` (playback), `crates/ratv-mrp/src/messages.rs` and the command lookups in `crates/ratv-mrp/src/player.rs`; verify against `crates/ratv/tests/both.rs` and `crates/ratv/tests/mrp.rs`
- [x] 1.3 Write `specs/device-services/spec.md` from `crates/ratv/src/companion/client.rs` (services), `crates/ratv-companion/src/message.rs` and `crates/ratv-companion/src/text_input.rs`; verify against `crates/ratv/tests/companion.rs`
- [x] 1.4 Write `specs/volume-and-outputs/spec.md` from `crates/ratv-mrp/src/volume.rs`, the volume part of `crates/ratv/src/mrp.rs` and the Companion volume calls; verify against the `VolumeState` unit tests and `crates/ratv/tests/mrp.rs`

## 2. ADRs

- [x] 2.1 Write `docs/adr/0018-scope-is-a-remote-control-with-a-display.md`; verify that the three items of README "Not supported" are in the excluded list, and say in the ADR that the README does not name the other items
- [x] 2.2 Write `docs/adr/0019-features-that-fail-on-the-device-are-not-shipped.md`; verify against `docs/mrp-virtual-touch.md`
- [x] 2.3 Write `docs/adr/0020-playback-follows-the-apps-command-list.md`; verify each cited commit with `git log`
- [x] 2.4 Write `docs/adr/0021-a-pressed-key-is-always-released.md`; verify each cited commit with `git log`

## 3. Validation

- [x] 3.1 Run `npx -y @fission-ai/openspec@2.4.1 validate remote-control --strict --no-interactive`; it passes
