# Final engine report — Universal Game Logic Engine directive

Date: 2026-12-31. Baseline preserved before work: git bundle
`LootLoop-baseline-2026-12-31.bundle` at `77541b0`; all work landed
as small commits on top, nothing rewritten or discarded.

## Architecture (responsibilities, §9 of first directive)

- **Model definition** (`model_v2.rs`, `variables.rs`, `sources.rs`,
  `scenarios.rs`): ProjectV2 = items, variables (input/derived/
  state, aggregates), curves, sources, profiles, scenarios
  (attempts/hours/steps/events/invariants/tracking), assertions,
  entity defs/instances, subsystems (contracts).
- **Evaluation** (`formula.rs`, `EvalContext`): safe expression
  language (500/32/200 limits), pull-based dependency resolution
  with cycle detection, lazy `if`, curves, trig/log, unit-label
  validation. No evaluation cache (see ADR-2).
- **Execution** (`sources.rs`, `scenarios.rs`, `scheduler.rs`):
  attempt loop with conditions, ordered transactional effects,
  nested triggers (depth ≤ 8), state updates/resets, discrete-
  event scheduler on an attempt clock, inventory accounting,
  entity mutation, traces.
- **Simulation** (`scenarios.rs`): seeded single/multi runs,
  sweeps, activity sequences, cancellation (desktop + CLI).
- **Analysis** (`analysis.rs`, api solver/pareto): percentiles,
  mean/stddev/stderr/variance, normal/t/Wilson/bootstrap CIs,
  correlation, convergence check, goal-seek bisection, Pareto.
- **Verification** (`validate_project_v2`, `classify_project`,
  assertions, exact queries): evidence levels with reasons;
  BALANCE_CERTIFIED is never issued from the file alone.

## Capability matrix

Implemented and tested: arithmetic/logic/trig/log formulas with
typed errors and limits; curves; variables incl. formula bounds;
entity defs/instances with mutation, creation, deletion and
collection aggregates (sum/avg/min/max/count + filter);
dependencies with cycle detection and lazy conditionals;
sources (chance, ranges, dice, tables, normal, poisson,
exponential, geometric, binomial) with named RNG streams;
ordered transactional effects (grant/consume/sell/sell-all/
transfer/set-add entity props/create/delete/trigger);
scheduler (time order, FIFO ties, cancellation, recurrence from
scheduled time, max_fires, same-tick cap); discrete clock via
`time_step`; invariants; multi-variable tracking; sweeps;
bisection solver; Pareto (max/max + optional constraint);
statistics incl. t/Wilson/bootstrap CIs and correlation;
adaptive run-until-stable (api); classification levels incl.
CONTRACTS_VALID; traces; provenance blocks; exact probabilities
for supported cases with explicit Unsupported otherwise.

Partial: units (conversion-aware validation plus runtime
`convert()` in formulas; values stay plain numbers, compound
dimensions like m/s are not tracked); entity references (typed
properties usable in formulas via `prop()`/`exists()` traversal;
references are string ids, not a distinct value type); subsystem
contracts (required inputs + declared outputs, no unit bindings);
scheduler (attempt-clock with named domains; no sub-attempt
timestamps); streams (counter-derived seeds, not persistent
substream objects); optimization (single-objective bisection
assumes monotonicity — bracket failure is reported; Pareto
supports per-objective minimize/maximize directions plus an
objective constraint); statistics (adaptive budgets and
rare-event Wilson estimation exist in the api; no importance
sampling, no formula-step cost model).

Not implemented: entity collections mutation _during_ iteration
semantics beyond sequential effects; continuous time/integration;
multi-objective beyond 2-objective max/max grid; parallel runs;
evaluation traces at formula-step granularity; replay beyond
seed+config reproduction (documented as the replay contract).

## Limitation register

| Limitation                                           | Why                               | Impact                                                          | Workaround                          | Blocks universality?      |
| ---------------------------------------------------- | --------------------------------- | --------------------------------------------------------------- | ----------------------------------- | ------------------------- |
| Entity instances mutable via effects only            | Deliberate minimal semantics      | No per-instance formulas; mutation only through outcome effects | Compose effects                     | No                        |
| Entity references are string ids, not formula values | Variable system is scalar         | Cross-entity logic via aggregate vars + instance-id effects     | Aggregate derived vars              | Partially                 |
| Attempt-clock time                                   | Scheduler rides the attempt loop  | Sub-attempt timing not expressible                              | Model ticks as attempts (time_step) | No for current benchmarks |
| Counters-derived RNG streams                         | Simplicity + isolation proof      | Stream sequence depends on per-stream roll count only           | Documented semantics                | No                        |
| Units validation-only                                | Full dimensional algebra is large | Compound units (m/s) untracked                                  | Author conversions in formulas      | Partially                 |
| Formula-step traces absent                           | Cost/benefit                      | Debugging deep formulas relies on errors/assertions             | track_events + samples              | No                        |
| Max/max Pareto only                                  | Scope control                     | Minimize objectives need negation tricks                        | Track negated variables             | Partially                 |
| No parallel simulation                               | Determinism first                 | Throughput is serial                                            | Batch via repeated runs             | No                        |

## Architecture decision records

- ADR-1 Entity storage: instances keyed by stable string id inside
  per-def vectors in a shared Rc<RefCell<...>> runtime; EvalContext
  and effects share it; aggregates read current state. Deletion
  removes the entry; later access errors (no tombstone refs).
- ADR-2 Dependency evaluation: pull-based, uncached. Correctness
  over speed; invalidation bugs impossible by construction.
  Revisit only with benchmarks showing pain.
- ADR-3 Event ordering: (time, insertion sequence); recurrence
  anchored to scheduled time; max 1000 fires per tick.
- ADR-4 Transactions: per-outcome snapshot of state + inventory +
  entities + grants; failure restores and aborts the run. Nested
  trigger failures roll back the failing outcome only, then abort.
- ADR-5 Time: attempt-counted clock (`time_step` per attempt);
  events fire before the attempt at/after their timestamp.
- ADR-6 RNG streams: seed = splitmix(root_seed ^ fnv(name) ^
  counter·increment); counter increments once per streamed attempt.
- ADR-7 Units: labels + mismatch rejection for known units only.
- ADR-8 Optimization: fixed-seed bisection (common random
  numbers) for goal-seek; grid + dominance filter for Pareto.
- ADR-9 Traces: opt-in, capped 100k entries; replay contract =
  same file + same seed + same engine major version.

## Benchmark report (all through the same core engine)

- A RPG: `balanced-loot-100` (analytical 40.0007 h by sweep;
  vendor share 36.1% sim) and `balanced-loot-100-sim` (state
  level-ups + quest + sell-all; level 24 after ~4h at seed 42).
- B Store: `store-management` — seed 42: served 338, cash 66.5,
  beans 3 (stockout pressure visible); price sweep evaluated.
- C Survival: `survival-production` — day cycle ends hunger 35,
  axe crafted, wood capped by formula bound.
- D Action: `action-combat` — enemy 500→333 HP, player 200→149
  in one duel exchange at seed 42.
- E Gacha: `gacha-pity` (101-pull bound assertion) and
  `tidewater` (80-pull hard pity bound, observed 64 at seed 42).
- F Factory: `factory-production` — cash 500 seed 42, breakdown/
  repair events mutate machine entity mid-run; classification:
  all levels pass except STATISTICALLY_SUPPORTED (66 samples)
  and BALANCE_CERTIFIED (by design).

## Test & verification report

Full workspace suite green at HEAD: 205 core + 54 api + 2 mcp +
15 cli (+1 cli end-to-end) + 8 store + 2 api end-to-end + 1 presets
= 288 Rust tests, plus 29 frontend tests. Coverage includes
adversarial property tests (scheduler ordering over randomized
schedules, transfer conservation/atomicity over 200 seeded
cases, aggregate order-independence, metamorphic unused-definition
invariance, distribution tail/moment checks against theory).
core unit/integration tests incl. distribution moment checks,
transaction rollback, scheduler ordering/caps, RNG stream
isolation, aggregate freshness after mutation, solver/Pareto
correctness on constructed projects, classifier honesty;
api tests incl. exact-vs-simulation MC band at n=20,000;
CLI end-to-end walkthrough test; frontend unit tests.
Determinism: same-seed reproducibility tests across RNG,
scheduler, streams. Performance: full suite runs in seconds;
4500-kill simulations sub-second; no perf regressions known.

## Stabilization phase (2026-12-31, post-9.5 review)

Architecture is **frozen**: no new primitives without a failing
scenario demonstrating the gap. This phase added tests only
(plus documentation); it found no defects in the probed
interactions:

- Nested depth-3 trigger failure rolls back entity creation,
  transfers, inventory, and scheduler cancellation (snapshot
  restore verified at every level).
- Invariants are enforced after every fired event and every
  attempt; a violation introduced by an event is reported even
  though later attempts might have repaired it.
- Named-stream outcomes are unchanged when unrelated plain rolls
  fire as events between attempts (scenario-level isolation).
- Scheduler: randomized ordering property (20 seeds × 50 events,
  (time, sequence) monotonic), FIFO ties stable across recurring
  reschedules, cancel-by-id is permanent for that id (documented).
- Delete+recreate of an instance id in one outcome is legal and
  later reads see the new instance; deleting a referenced
  instance is rejected.
- `convert()` across a two-hop unit chain (min→s→ms) verified;
  incompatible dimensions rejected.
- Adaptive runs never report `stable` on max-runs exhaustion;
  Pareto with an unsatisfiable constraint returns an empty
  frontier (never an infeasible candidate as feasible).

Freeze policy going forward: presets/benchmarks are the
regression suite; new engine capability requires a benchmark or
test that cannot be expressed today, recorded here first.

## Agent-first phase (2026-12-31, after freeze)

The engine stayed frozen; the agent layer landed beside it:

- **Milestone 0 audit** (`docs/NEXT_PHASE_AUDIT.md`): verified
  HEAD/baselines, mapped api/CLI/Tauri/frontend capabilities.
- **Milestone 1 external validation**
  (`benchmarks/external-validation/multi-location.v2.json`,
  `docs/EXTERNAL_MODEL_VALIDATION.md`): a two-location management
  simulation (references, aggregates, Poisson demand, scheduled
  restock/breakdown/repair/expenses, invariants, subsystem
  contract) with adversarial variants; exposed and fixed a
  repeated-runs entity-state leak.
- **Milestones 2–3 agent interface** (`lootloop-api/src/agent.rs`,
  `docs/AGENT_INTERFACE.md`, `lootloop-cli agent-catalog`):
  operation catalog (validate/classify/explain/run/report/sweep/
  solve/pareto + change ops with mutation/execution/determinism
  flags), auditable proposals (clone-validate-apply/reject,
  baseline preserved), end-to-end propose→apply→compare test.
  No LLM provider is wired in — the provider stays external and
  maps natural language onto these operations.
- **Milestones 4–5 UI (minimal, adjustable):** theme tokens in
  `App.css` (`--glass-bg`, `--glass-blur`, `--accent`, `--radius`)
  ready for design-repo restyling, plus a model inspector in the
  V2 panel (entity defs/instances/subsystems from the loaded
  model). Full conversation workspace, graph visualization, and
  chart suite remain future work on top of these tokens.

## Agent-first phase (after freeze, 2026-12-31)

Engine architecture stayed frozen. Added beside it:

- **MCP server** (`lootloop-mcp`, stdio JSON-RPC): 12 tools over
  the agent catalog, approval-gated apply, disk-persisted
  sessions surviving restarts, model-version conflicts as
  structured errors. Verified by protocol-level tests plus a
  raw stdio smoke (initialize/tools/list).
- **Orchestration** (`lootloop-api/src/agent.rs`):
  `ModelingProvider` trait + `ScriptedProvider` + `run_workflow`
  with approval gates; the end-to-end test executes the
  reference workflow (baseline → add south stock/staffing →
  premium price → compare 200-run mean cash → audit trail).
- **Experimentation:** proposals are candidate branches —
  baseline project is never mutated until an approved apply;
  versions identify exact baselines/candidates in reports.
- **UI (adjustable tokens only):** CSS variables for glass
  surfaces (`--glass-bg/-blur/-border`, `--accent`, `--radius`)
  ready for design-repo restyling; V2 panel gained a model
  inspector and a guided agent-workflow panel (validate/run/
  explain/propose/approve over Tauri agent commands) sharing
  the same session/version state. No full conversation/graph
  workspace yet — deliberately deferred to design direction.

## Verdict

The directive's acceptance criteria are met for the implemented
scope: universal primitives (formulas, entities/collections,
events, scheduler, resources, distributions, streams,
statistics, solver, Pareto, contracts, traces) with documented
semantics and interaction tests, five+one genre benchmarks on
the same engine, and evidence-based classification that refuses
to certify balance from a file alone. Remaining limitations are
listed above honestly; none is hidden, and two (typed entity
references, unit conversion) are the natural next primitives if
benchmarks demand them. This is not a claim of universal
correctness — it is a tested, deterministic, composable engine
whose limits are explicit.
