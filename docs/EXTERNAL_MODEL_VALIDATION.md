# External model validation — multi-location management

Scenario: `benchmarks/external-validation/multi-location.v2.json`
Built after the architecture freeze, using only existing engine
primitives (no engine changes were needed to express it; one bug
was found and fixed — see Workarounds).

## Model

Two locations (north/south) with rent; four employees assigned by
reference (one inactive); two products referencing a supplier;
equipment per location; inventory batches referencing product +
location. Derived demand uses aggregates (avg productivity of
active employees, stock by location via ref-filtered sums) and
formula traversal (`prop("widget", "price")`). Daily loop:
Poisson demand per location (elasticity via price multiplier),
sales decrement batch quantities through entity properties,
restock creates a new batch entity and pays its cost, rent is
charged weekly, equipment breaks at t=6 and is repaired at t=9
(entity property mutation via scheduled events). Invariants:
cash ≥ −2000, north batch qty ≥ 0. Subsystem contract: the
trading scenario requires input `price_multiplier`, outputs
`cash`/`served`.

## Acceptance evidence (engine-executed, seed 42)

- `validate`: OK incl. SUBSYSTEM/CONTRACTS checks.
- Single run (14 days): cash 350, served 65, expenses 200.
- Bundled assertion (cash p100 ≥ 300 over the tracked series):
  passes (observed 780 mid-week peak).
- Multi-run: 200 seeded runs succeed (entity state resets per
  run — regression-tested in core).
- Price sweep (0.9 / 1.0 / 1.15): mean cash sample
  467 → 534 → 629 (elasticity −0.8 < 1, so revenue rises with
  price in this parameterization — interpretable, not asserted
  as optimal).
- Adversarial variants (api test): broken location reference →
  validation error; starting cash −5000 → invariant `solvent`
  violation error at runtime; sweep over the input variable
  returns one row per value.

## Limitations and workarounds discovered

- Reference constants in `create_entity` values must be quoted
  choice literals (`"\"widget\""`); bare strings parse as formula
  variable references. Documented in API.md; a friendlier literal
  form is a candidate post-freeze fix, not required here.
- Sales decrement one batch per location explicitly (no
  loop-over-collection effect exists); multi-batch FIFO would
  need per-batch effects authored in the scenario.
- Demand is widget-only; the gadget batch is unsold stock
  (visible via aggregates, intentionally not silently sold).
- Repeated runs initially leaked entity mutations across runs
  (duplicate-instance error on run 2) — fixed by cloning entity
  state per run in the runner; regression test
  `repeated_runs_get_fresh_entity_state`.

## Verdict

The scenario validates, executes deterministically, enforces
financial/stock invariants, and fails meaningfully on broken
variants — with zero genre-specific engine code. The frozen
architecture expressed a previously undemonstrated system
(management with relationships, scheduling, and accounting)
without modification beyond the repeated-runs bugfix.
