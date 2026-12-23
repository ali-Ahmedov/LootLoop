# lootloop-core

Deterministic loot-balancing engine core: domain models, validation,
exact probability, seeded Monte Carlo simulation, balance assertions,
and configuration comparison. It depends on no UI framework, no Tauri,
no persistence, and no network — domain objects are validated in memory
and every result is reproducible from config + seed.

Modules:

- `model` — project/items/categories/variables/sources/tables/outcomes
  and selection configurations (serde types; invariants are documented
  in the LootLoop workspace specification, which lives outside this
  repository in the workspace `agents/` folder).
- `error` — `CoreError` conventions (`Validation` / `Unsupported` /
  `Internal`) mapped to public `ApiError` codes by `lootloop-api`.
- `rng` — deterministic seeded RNG (SplitMix64): identical seed and
  config reproduce identical unit streams across runs and platforms.
- `exact` — analytical probabilities and expected quantities per
  mechanic (no-replacement inclusion via a draw-limited subset DP;
  tables whose DP state budget is exceeded return Unsupported there
  rather than an approximate number).
- `comparison` — two-configuration comparison: per-outcome/item
  probability and expected-quantity deltas with presence flags, plus
  assertion regression/improvement detection.
- `assertions` — balance assertions (probability/expected-quantity
  ranges, within-N-attempts, max probability) evaluated exact-first,
  returning PASS/FAIL/UNSUPPORTED with actual vs expected values.
- `simulation` — seeded Monte Carlo over attempts: per-outcome and
  per-item frequencies and expected quantities with run metadata
  (seed + iterations). Estimates only, never exact claims.
- `selection` — executable attempt semantics per mechanic over a
  `RandomSource`, with pre-validation before any draw is consumed.
- `validation` — whole-project validation returning structured
  per-path issues (`validate_project` / `ensure_valid`).
- `mechanic` — the pluggable distribution seam: `Mechanic` trait,
  declared capabilities (exact probability / expected quantity /
  simulation), and `MechanicRegistry`. Behavior dispatch grows here as
  mechanics are specified (LL-006 onward) without engine rewrites.

Invariants the model layer relies on (enforced by validation, LL-007):
ids non-empty and unique per collection; every reference resolves;
item and category names non-empty; numeric variable values finite;
every reward table has at least one outcome; weights finite and ≥ 0;
independent-roll probabilities present iff the mechanic is
`independent_rolls` and always within [0, 1]; quantity ranges
`1 ≤ min ≤ max`; weighted mechanics have positive total enabled weight;
no-replacement draw maxima do not exceed distinct selectable outcomes.
Disabled outcomes are excluded from calculations but still validate fully.
