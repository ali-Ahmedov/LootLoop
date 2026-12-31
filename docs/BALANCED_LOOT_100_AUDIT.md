# Audit: Balanced Loot 100 (40h) — engine-only review

Scope: `fixtures/v2/presets/balanced-loot-100.v2.json` as generated
2026-12-31. Method: LootLoop CLI only (`validate`, `sweep`, `run`,
`assert`, multi-run). No external calculators; config arithmetic is
labelled as such. **No configuration changes were made by this audit.**

## 1. Implemented vs formula-only

| Mechanic                                           | Status                                                                                                                                                                                                                                                                                |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Level-up curve (minutes, XP-to-next)               | Formula-only. `level` is an **input**; `xp_progress` (state) resets at threshold, but nothing increments `level`.                                                                                                                                                                     |
| Quest XP (40%) / quest gold (25%)                  | Assumed in the 0.6 kill-XP divisor; **no quest source exists** in the preset.                                                                                                                                                                                                         |
| Kill XP/gold, enemy mix, drop rolls, rarity tables | Genuinely simulated (chance/dice/weighted sources, nested triggers).                                                                                                                                                                                                                  |
| Vendor income                                      | **Not transacted in the preset.** Items land in `inventory`; sell values are item/derived properties. The 36.1% figure is inventory × sell-value arithmetic on simulation output, not gold flowing through a sell effect (the engine's `sell_item` effect exists but is unused here). |
| Time advancement                                   | Derived only (`minutes_per_level`); no clock state.                                                                                                                                                                                                                                   |
| Weight normalization                               | Engine normalizes weighted tables by total weight — confirmed by exact-math path and by simulation counts (LL-027 tests). Weight sums 100.05/100.3/100 are therefore harmless but sloppy.                                                                                             |

All three missing transitions **are expressible with today's engine**
(level as state + a threshold outcome doing `level += 1`,
`xp_progress -= xp_to_next`; quest source; `sell_item` outcome) —
the preset simply doesn't wire them. That is a preset gap, not an
engine gap.

## 2. Progression (engine sweep, analytical)

| Level | Min/level | XP to next | Gold/min (coins) | Mythic sell |
| ----- | --------- | ---------- | ---------------- | ----------- |
| 1     | 8.00      | 1,000      | 12               | 432         |
| 25    | 13.43     | 17,791     | 76               | 2,739       |
| 50    | 22.74     | 58,559     | 521              | 18,761      |
| 75    | 34.25     | 131,021    | 3,569            | 128,482     |
| 99    | 46.90     | 235,688    | 22,631           | 814,726     |

Sweep sum over levels 1–99 = **2400.04 min = 40.0007 h** (target hit
analytically). This verifies the _formula_, not a simulated
playthrough: at a constant 7.5 kills/min with 60% kill-XP share.

## 3. Economy (simulation, seed 5, 4,500 kills per level)

Vendor share (inventory × engine sell values; total = coin + quest
(0.625×coin) + vendor): **36.1–36.3% at every level tested**
(1/25/50/75/99), target 35%. Level-invariance is by construction:
sell values and coin gold both scale with `gold_per_min`.

200-run reliability at level 35 (450 kills/run): vendor/hour
p10/p50/p90 = 5,265 / 7,575 / 13,095 gold against 9,857 coin/hour →
vendor share roughly **25% / 34% / 45% per hour**. The mean is
calibrated; the hourly experience is mythic-lottery-driven.

Gold growth is the main design risk: 12/min at L1 → 22,631/min at
L99 (L50→L100 ≈ 21×). Relative prices are immune (priced in minutes
of income); any _fixed_ price elsewhere in a real game would break.

## 4. Loot (config arithmetic on engine-normalized probabilities)

Per-kill probability = enemy mix (0.90/0.09/0.01) × drop chance
(0.1064/0.60/1.0) × normalized rarity weight.

| Rarity    | P/kill | /hour | /40 h | P(none in 40 h) | Median kills to first |
| --------- | ------ | ----- | ----- | --------------- | --------------------- |
| Common    | 8.37%  | 37.6  | 1,506 | ~0              | 8                     |
| Uncommon  | 4.63%  | 20.8  | 833   | ~0              | 15                    |
| Rare      | 2.10%  | 9.4   | 377   | ~0              | 33                    |
| Epic      | 0.67%  | 3.0   | 121   | ~0              | 103                   |
| Legendary | 0.17%  | 0.78  | 31.1  | ~0              | 400 (0.9 h)           |
| Mythic    | 0.041% | 0.18  | 7.37  | 0.06%           | 1,693 (3.8 h)         |

Bad-luck exposure is concentrated in Mythic: P(no Mythic in first
10 h) ≈ 15.9%, first-Mythic median 3.8 h, no pity/guarantee exists.

## 5. Sensitivity (theoretical, from the formulas)

- Kill rate ±20% (XP table unchanged): 40 h → **33.3 h / 50.0 h**.
  Shares unchanged (both sides are per-kill).
- All drop chances ±20%: vendor share 35% → **39.2% / 30.1%**.
- Gold growth 1.08 → 1.06 / 1.10 per level: L99 coin income
  ≈ 3,640 / ≈137,000 per min (6.2× down/up) — relative prices hold
  only while prices stay defined in minutes of income.

## 6. Risks ranked

1. **High — "40 hours" is analytical, not simulated.** Level never
   increments in the preset; quest XP is an assumed divisor.
2. **High — vendor income is measured, not transacted.** No
   `sell_item` wiring; duplicates/inventory limits unmodeled.
3. **Medium — kill-rate constancy.** ±20% kill rate swings the
   campaign 33–50 h.
4. **Medium — no Mythic bad-luck protection** (15.9% chance of a
   dry first 10 h; boss pity counter is expressible today).
5. **Medium-low — hourly vendor variance** (share p10–p90 ≈ 25–45%).
6. **Low — weight sums ≠ 100** (engine normalizes; verified).
7. **Low — exponential gold** (21× L50→100; safe only under
   minutes-of-income pricing discipline).

## 7. Recommended changes (not applied)

1. Wire a true progression simulation: state `level`, threshold
   outcome (`level += 1`, `xp_progress -= xp_to_next`), a quest
   source supplying 40% XP / 25% gold, and a clock. Re-verify the
   40 h sum as a simulated median, not just a sweep.
2. Transact vendor income with `sell_item` outcomes (or an explicit
   sell-all step) so the 35% share is gold in `final_state`, and
   re-run the level 1/25/50/75/99 checks.
3. Add boss Mythic pity (counter state variable, chance override at
   N boss kills — the gacha preset pattern).
4. Normalize rarity weights to exactly 100 in the file.
5. Keep presets as-is until 1–3 land; do not certify "balanced"
   beyond: _analytically calibrated, simulation-sampled_.

## Verdict

The 40-hour target **is achieved analytically** (engine sweep:
2400.04 min) and the 35% vendor target **holds in expectation at
every level tested** (36.1% simulated). It is **not yet demonstrated
as a simulated playthrough**: level-ups, quest income, and vendor
transactions are represented by formulas/assumptions rather than
state transitions. Baseline preset: keep. Certification: withheld
pending items 1–2 above, both expressible with the current engine.
