# Agent interface contract

The agent layer is a client of `lootloop-api` (same code paths as
CLI and desktop). No LLM provider is wired into the engine; a
future provider maps natural language onto these operations.
The engine remains the sole calculator: every numeric claim an
agent makes must come from an operation result below.

## Operation catalog

`lootloop-cli agent-catalog` prints the machine-readable catalog
(`lootloop_api::agent::operation_catalog`). Each operation
declares: stable id, mutates_model, executes_simulation,
cancellable, deterministic, requires_confirmation, auditable.

Read/execute operations (structured JSON in/out via
`execute_operation`):

| id               | Backed by                                                          |
| ---------------- | ------------------------------------------------------------------ |
| `validate`       | `validate_project_v2`                                              |
| `classify`       | `classify_project` (evidence levels)                               |
| `explain`        | `explain_variable` (resolution trace)                              |
| `run` / `report` | `scenario_report` (seeded, cancellable variant exists for desktop) |
| `sweep`          | core sweep over an input variable                                  |
| `solve`          | `solve_for_target` (bisection, fixed-seed evals)                   |
| `pareto`         | `pareto_frontier` (directions + constraint)                        |

Change operations (auditable, confirmation-gated):

- `propose_change(kind, reason)` — applies the change to a
  **clone**, validates it, and records a `ChangeRecord`
  {id, kind, target, previous, new_value, reason, validation,
  status: "proposed"}. The live model is never mutated by a
  proposal.
- `apply_change(id)` — re-validates the candidate; on success
  swaps it in and marks the record `applied`. Invalid or
  non-proposed records are rejected with structured errors.
- `reject_change(id)` — marks the record `rejected`; model
  untouched.

Change kinds: `set_variable_default`, `set_derived_formula`,
`set_scenario_input`, `set_source_field` (probability/mean/
stddev/rate/min/max).

## Workflow contract (staged)

1. **Extract** requirements from the user's description into a
   structured spec — confirmed facts vs labelled assumptions
   (the provider's job; assumptions stay inspectable in the
   resulting model as ordinary inputs/defaults).
2. **Propose** the model plan before construction.
3. **Construct** through change proposals (or whole-model
   documents validated by `validate` before acceptance).
4. **Validate** — resolve errors systematically; never weaken
   constraints to pass.
5. **Baseline** — seeded run; record seed, runs, metrics,
   validation status, limitations.
6. **Analyze** — interpret only executed results; distinguish
   hypothesis / predicted / executed / statistically supported.
7. **Propose changes → approve/reject → re-execute → compare**
   (baseline preserved as the pre-change project JSON).

## Error schema

CLI: `--json-errors` yields `{"ok":false,"code":N,"error":"…"}`
on stderr with documented exit codes (0 ok, 2 usage, 3 io,
4 validation, 5 runtime, 6 unsupported-exact, 7 assertion
failed, 8 cancelled). Api functions return `CoreError`
(Validation / Unsupported / Internal / Cancelled) — machine
readable and field-pathed (`project.scenarios[0].source_id: …`).

## Boundaries

- No agent operation bypasses `validate_project_v2`.
- Simulation numbers in any agent narrative must cite an
  operation result (results carry provenance: seed, streams,
  engine version).
- The desktop app and CLI are peers of the agent layer, all
  consuming the same api; replacing any one leaves the others
  intact.
