# Tasks

## 1. Workflow

- [x] 1.1 `release.yml` `check`: outputs `version` and `crates` from the step "Check crate versions"
- [x] 1.2 `release.yml` `publish`: no `attestations: write`, no step that selects the files, no attest step
- [x] 1.3 `release.yml`: new job `attest` as design.md describes

## 2. Docs and checks

- [x] 2.1 `CONTRIBUTING.md`: the release text and the first release step 5
- [x] 2.2 ADR 0043, supersedes part of ADR 0031; `docs/adr/README.md` index
- [x] 2.3 `npx -y @fission-ai/openspec@2.4.1 validate attest-in-own-job --strict --no-interactive` passes
- [ ] 2.4 After the first tag run: the jobs `publish` and `attest` pass and each crate has an attestation
