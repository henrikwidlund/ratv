# Architecture Decision Records

An **ADR** records _one_ architectural or engineering decision, its context, and its consequences,
so that the reason for the decision can still be found later. When a future reader asks "why is it
built this way?", the answer is in an ADR, not only in the memory of the people who made it.

These are the project's **durable** decisions. They are outside `openspec/` on purpose: a change is
archived when its work is done, a decision stays. The OpenSpec `spec-driven-with-adr` schema writes
and reviews them here. The design step reads the ADRs that are in force (it follows the
`Supersedes:` links), and the adr step after it records new ones. See
[docs/workflow.md](../workflow.md) and [openspec/README.md](../../openspec/README.md).

## Conventions

- **Path and name:** `docs/adr/NNNN-kebab-title.md`. `NNNN` has leading zeros and goes up by
  one for each new ADR. A number is never used twice, and a file is never renamed after the merge,
  because other files link to it.
- **One decision per record.** If it needs two decisions, it needs two ADRs.
- **Format:** title, a small header table (Status, Supersedes, Date, Deciders, Related), then
  Context / Decision / Consequences.
- **Immutable once accepted.** Do not change what an accepted ADR decides. Record a **new** ADR
  whose `Status` is "accepted, supersedes ADR-NNNN" and whose `Supersedes:` field names the old
  one, and do not change the old file. ADRs are history.
- **Keep it short.** An ADR is a short text. If it needs much more than a page, it is probably a
  change, not an ADR.

## Index

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-adopt-openspec.md) | Adopt OpenSpec (`spec-driven-with-adr`) as the spec-driven workflow | Accepted |
