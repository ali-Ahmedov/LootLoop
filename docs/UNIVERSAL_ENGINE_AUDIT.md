# Universal engine audit (2026-12-31)

Gap audit of `lootloop-core`/`lootloop-api`/`lootloop-cli` against the
Universal Game Logic Engine directive, before new abstractions.
Status: **exists** (implemented + tested), **partial**, **missing**.

## 3.1 Mathematical expressions (`formula.rs`)

Exists: `+ - * / %`, comparisons, `and/or/not`, unary `-`, lazy `if`,
`min/max/clamp/floor/ceil/round/abs/sqrt/pow/log/exp`, curves
(step/linear, clamped), choice strings, typed errors (unknown name,
cycle, type mismatch, div-by-zero, overflow/non-finite), limits
(500 chars / depth 32 / 200 nodes), deterministic evaluation.

- PARTIAL: no trigonometric functions; no aggregation/statistical
  functions inside formulas (collections don't exist, see 3.2);
  no unit system (units are documentation labels only).
- Exists: piecewise = `if` chains + curves. Safe division errors
  instead of producing inf/NaN.

## 3.2 Variables, entities, state (`variables.rs`, `model_v2.rs`)

Exists: scalar number/boolean/choice variables; input/derived/state
roles; defaults; bounds (incl. formula bounds over inputs);
options enforcement; state snapshots per run (`final_state`);
per-run item inventory map.

- PARTIAL: no entity instances or collections of entities — a
  scenario with N similar entities declares N flat variables (or
  uses `inventory` for item counts). No vectors/indexed values;
  formulas cannot index or aggregate collections.
- PARTIAL: no immutable-config vs mutable-state type distinction
  beyond role semantics (derived never mutates — enforced).

## 3.3 Dependency engine (`EvalContext`)

Exists: on-demand resolution with memoization-free recursive
evaluation, cycle detection (derived graph + visiting set), shared
dependencies, conditional dependencies via lazy `if`.

- PARTIAL: evaluation is pull-based per read, not a maintained
  incremental graph (correct, deterministic, but recomputes).
  Cross-entity references don't exist because entities don't (3.2).

## 3.4 Events and state transitions (`sources.rs`, `scenarios.rs`)

Exists: sources as event-like rolls with conditions, ordered
effects (add/subtract/multiply/set/grant/consume/sell/trigger),
nested triggers depth ≤ 8 with static cycle rejection, state
updates on attempt/success/failure, resets, stop conditions,
activity `steps` sequencing.

- PARTIAL: ordering = declaration order (no priorities); effects
  are **not transactional** (a failing later effect leaves earlier
  effects applied — run aborts with error); no delayed/recurring
  scheduling beyond steps/counters; no event cancellation object
  (condition gating is the mechanism).

## 3.5 Time (`scenarios.rs`)

Exists: discrete attempts, hours × attempts/hour duration
(min-of-fields), stop conditions, tracked samples per attempt.

- MISSING/PARTIAL: no scheduled/delayed events, no continuous
  time, no multi-scale clocks, no pause/advance API. Time is
  attempt-counted; durations are derived, not first-class.

## 3.6 Resources and accounting

Exists: state variables as resources; `inventory` map with
cumulative `grants_total`; consume/sell with insufficient-holdings
errors; capacity via variable bounds; conversion via effect values.

- PARTIAL: no transfer-between-entities primitive (single-agent
  runs; transfer = paired consume+grant authored by hand), no
  reservations, no conservation accounting/report.

## 3.7 Probability and randomness (`rng.rs`, `ranges.rs`, `dice.rs`)

Exists: seeded deterministic RNG (same seed → same streams);
uniform int/decimal ranges; Bernoulli; categorical weighted;
sampling with/without replacement; dice (keep/crits/target);
exact enumeration for supported cases with an explicit cap.

- MISSING: normal, Poisson, exponential distributions (needed by
  benchmarks B/C/D). Binomial only via dice-count sums.
- PARTIAL: single RNG stream (no independent substreams); streams
  are reproducible but splitting scenarios requires seed offsets.

## 3.8 Statistical simulation (`analysis.rs`, `scenarios.rs`)

Exists: repeated seeded runs, mean/median(p50)/p90/stddev/stderr,
percentile & mean assertions, sweeps, time-to-target, multi-run
aggregation, cancellation.

- PARTIAL: no confidence-interval or variance helper (stddev
  exists; CI is arithmetic on top), no correlation (single tracked
  series per run), no convergence/adaptive budgets, no rare-event
  machinery beyond large seeded runs.

## 3.9 Optimization and solving

Exists: parameter sweeps (one input variable, candidate values).

- MISSING: goal-seeking/calibration (bisection on a target
  statistic), constraint solving, multi-objective optimization.
  (The 40 h curve solve was done by hand-driving `sweep` output.)

## 4. Scenario composition

Exists: profiles, reusable sources/curves/variables shared across
scenarios, nested triggers, steps. PARTIAL: no subsystem packaging
or input/output contracts beyond the project file itself.

## 6. Evidence / validation levels

Exists: `validate` (formula/model/config checks), assertions with
exit codes, exact-vs-simulation labelling (exact / unsupported),
exit-code taxonomy, `--json-errors`.

- MISSING: the §6 classification levels as produced evidence
  (FORMULA_VALID … BALANCE_CERTIFIED), evaluation/event traces,
  provenance records beyond seed+config in reports.

## 8. Benchmark suite

- A RPG progression/loot: exists (`balanced-loot-100`, formula-level;
  level-up/quest/sell wiring pending — see its audit).
- B Store management: missing preset (expressible now except
  Poisson arrivals).
- C Survival production: missing preset (expressible: state
  resources, consume/grant, bounds as capacity).
- D Action combat: partial (`emberdeep` simplified; cooldowns via
  state counters/gating, no normal distribution).
- E Gacha economy: exists (`gacha-pity`, `tidewater`).

## Implementation sequence (dependency order)

1. Distributions: normal, Poisson, exponential sources (§3.7) —
   unblocks B, C, D fidelity.
2. Trig functions in formulas (§3.1) — small, independent.
3. Transactional outcome effects (§3.4) — snapshot/rollback.
4. Goal-seek solver (§3.9): bisection in analysis + CLI `solve`.
5. Confidence intervals (§3.8) + validation-level classifier (§6).
6. Benchmark presets B, C, D; upgrade A with level-up/quest/sell
   wiring; all through the same engine, no genre code.
7. HARDEST/PARTIAL accepted limits documented, not hidden:
   entities/collections, continuous/scheduled time, multi-objective
   optimization, parallel simulation.
