# Tasks

## 1. Spec

- [x] 1.1 `quality-gates`: new requirement "OpenSpec schema validation", with a scenario
- [x] 1.2 The `openspec` job of `.github/workflows/ci.yml` runs `schema validate spec-driven-with-adr` (commit `587a404`)
- [x] 1.3 `openspec/README.md`: the section "Validation" names the schema check
- [x] 1.4 `npx -y @fission-ai/openspec@2.4.1 validate ci-validates-openspec-schema --strict --no-interactive` passes
