# Next-phase audit (agent-first direction)

Date: 2026-12-31. HEAD at audit: `afe3184` (279 Rust tests + 27
frontend tests green, CI green). Engine baselines preserved in
git bundles at `77541b0` and `f5e5edc`; architecture frozen —
new primitives require a failing scenario first.

## Current architecture

- `lootloop-core`: deterministic engine (formulas, variables,
  entities/aggregates/references, sources/distributions, effects,
  scheduler, scenarios, exact math, statistics, solver/Pareto).
- `lootloop-api`: v2 parsing/validation, reports (single/multi/
  cancellable), solver, Pareto, adaptive runs, rare-event
  estimation, explain traces, classifier, migration, preset
  assertions. This is the natural agent client surface.
- `lootloop-cli`: structured JSON operations over the api
  (`run/report/exact/sweep/solve/pareto/assert/compare/validate/
classify/explain/migrate/schema`, `--json-errors`, exit codes
  0/2/3/4/5/6/7/8).
- `lootloop-store`: SQLite persistence for v1 projects.
- Desktop (Tauri + React): v1 editor (items/tables/simulate/
  compare/assertions, SQLite projects) and a **V2 scenarios panel**
  (preset loader, validate, seeded/multi/cancellable runs,
  summary with sparkline + histogram, raw JSON). No agent surface,
  no entity/subsystem inspector, no change-preview workflow yet.

## Model serialization contract

Project file = `{schema_version: 2, project: {...}}` JSON.
Machine-readable schema: `lootloop-cli schema`
(`crates/lootloop-cli/assets/schema-v2.json`); human reference:
`docs/API.md`. Same file runs identically via CLI, api, Tauri
commands (`validate_v2_project_command`,
`run_v2_scenario_command`, `migrate_v1_command`,
`cancel_v2_run_command`), and tests. Determinism contract in
API.md (same file+seed+engine major+platform; libm last-ulp
caveat for transcendentals).

## Existing agent-usable operations (verified)

Validate, classify (evidence levels), explain (resolution trace),
run/report (single/multi/cancellable), sweep, solve (bisection),
pareto (directions + constraint), assert (incl. bundled presets),
compare, exact, migrate, run-until-stable (api), rare-event
estimator (api). Structured errors via `--json-errors`.

## Missing agent-facing operations (this phase fills)

- A typed operation layer with stable ids, input/output/error
  schemas, mutation/execution/cancellation/determinism flags.
- Auditable change proposals: preview diff → validate → apply or
  reject, with baseline preservation (candidate ≠ baseline).
- Model-construction operations beyond patching scalars
  (add variable/source/entity/instance/event) — covered by
  applying whole-model proposals through the same validation path
  (see AGENT_INTERFACE.md); no LLM provider is wired in this
  phase (provider stays external and replaceable).

## Integration risks

- Tauri commands are coarse (whole-project JSON in/out); the
  agent layer must sit in `lootloop-api`, not the desktop shell,
  so CLI/api/agent share one implementation.
- Frontend must never recompute simulation results (charts read
  engine output only) — preserved.
- Proposal application must go through `validate_project_v2`
  before acceptance; invalid proposals are records, not merges.

## Limitations agents must respect (engine contract)

Exact queries return Unsupported for state-reading mechanics;
streams are counter-derived; time is attempt-clock based;
invariants checked per event/attempt; BALANCE_CERTIFIED is
never issued from the file alone. Full register:
`docs/FINAL_ENGINE_REPORT.md`.
