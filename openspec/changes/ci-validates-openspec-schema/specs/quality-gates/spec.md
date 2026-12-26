# Spec Delta

## ADDED Requirements

### Requirement: OpenSpec schema validation
CI SHALL validate the workflow schema of the project, `spec-driven-with-adr`, in the OpenSpec job
with the pinned version of the OpenSpec CLI, and SHALL fail when the schema is not valid.

#### Scenario: Schema that is not valid
- **WHEN** a pull request changes `openspec/schemas/spec-driven-with-adr/schema.yaml` so that it is not a valid schema
- **THEN** the OpenSpec job fails
