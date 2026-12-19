# Tasks

The work is done: this change records behavior at `eb855fe`. Each task points to the file it
produced.

## 1. Specs

- [x] 1.1 `specs/build-features-and-platforms/spec.md`: features, API per feature, protocol crates, platforms, toolchain, profiles, docs.rs; checked against `Cargo.toml`, `crates/*/Cargo.toml` and `crates/ratv/src/lib.rs`
- [x] 1.2 `specs/release-and-licensing/spec.md`: release workflow, license files, `deny.toml`, audit, Dependabot, `scripts/update-locks.sh`, `SECURITY.md`; checked against `.github/workflows/{release,audit}.yml` and the files named
- [x] 1.3 `specs/quality-gates/spec.md`: CI jobs, lints, feature loop, coverage, time limits, fuzzing, allocation tests, benches, wait rules, log test, fakes, SonarQube; checked against `.github/workflows/{ci,fuzz,sonarqube}.yml`, `CONTRIBUTING.md`, `fuzz/Cargo.toml` and `crates/ratv/tests/`

## 2. ADRs

- [x] 2.1 `docs/adr/0026-pure-rust-edition-2024-msrv-1-100.md`
- [x] 2.2 `docs/adr/0027-strict-workspace-lints.md`
- [x] 2.3 `docs/adr/0028-dual-license-mit-or-apache-2-0.md`
- [x] 2.4 `docs/adr/0029-ship-the-bunatv-license-with-ratv-mrp.md`
- [x] 2.5 `docs/adr/0030-every-feature-set-is-checked-in-ci.md`
- [x] 2.6 `docs/adr/0031-releases-come-from-tags.md`
- [x] 2.7 `docs/adr/0032-tests-wait-for-events-with-one-limit.md`

## 3. Validation

- [x] 3.1 Run `openspec validate build-and-quality --strict`; it passes
