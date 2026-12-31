# Genre presets (v2)

Example v2 projects demonstrating the public model only — no engine
privileges. Each file parses with `lootloop-cli validate`, runs with
`lootloop-cli run`, and is covered by tests in
`crates/lootloop-api/src/model_v2.rs`.

- `rpg-grind.v2.json` — chance battles feeding XP/gold ranges, an XP
  curve (`xp_curve`), derived `xp_needed`, two profiles (novice/
  veteran), and a stop at 300 XP. Try:
  `lootloop-cli sweep fixtures/v2/presets/rpg-grind.v2.json --var level --values 1,5,10`
- `gacha-pity.v2.json` — soft/hard pity: derived chance
  `min(0.006 + 0.01 * counter, 1)` with state update rules; first
  featured weapon guaranteed within 101 pulls. Try:
  `lootloop-cli run fixtures/v2/presets/gacha-pity.v2.json --seed 42`
- `looter-shooter.v2.json` — weighted-single enemy drops,
  independent-roll ambush loot, and a d20 headshot check with
  `keep: {mode, count}`. Try:
  `lootloop-cli exact fixtures/v2/presets/looter-shooter.v2.json --item rifle`

Balance examples (converted from a generated three-scenario document;
all numbers are formula-based, simplified where noted):

- `ashfall.v2.json` — RPG levelling: `xp_to_next` and `gold_per_min`
  as derived pow() formulas, `reset_when` level-fill, 5.41% drop roll
  into the rarity weight table (70/22/6.5/1.3/0.2), sell values priced
  in minutes of income. Try:
  `lootloop-cli sweep fixtures/v2/presets/ashfall.v2.json --var level --values 1,10,30,49`
- `tidewater.v2.json` — idle tycoon math: exponential upgrade costs
  `30 * 1.15^(n-1)`, milestone-doubled output, and gacha pity
  (0.8%, +5pts/pull from 61, 100% at pull 80). Try:
  `lootloop-cli run fixtures/v2/presets/tidewater.v2.json --seed 42`
- `balanced-loot-100.v2.json` — generated to spec: six rarities
  (common→mythic), level cap 100, 40.0h to cap solved with the CLI
  sweep (`minutes_per_level = 8 + 39.46·((level−1)/99)^1.4`, engine
  sum over levels 1–99 = 2400.0 min), drop rates solved for a 35%
  vendor-gold share at level 35 (normal 10.64%, elite 60%, boss 100%;
  enemy mix 90/9/1 via d100). Try:
  `lootloop-cli sweep fixtures/v2/presets/balanced-loot-100.v2.json --scenario measure-level --var level --values 1,25,50,75,99`
Universal-engine benchmarks (same engine, no genre code):

- `store-management.v2.json` — Poisson customer arrivals with
  price-elastic demand, stock/cash accounting, restock steps.
- `survival-production.v2.json` — gather/hunt/craft/eat/night steps,
  capacity bound as a formula over an input, hunger clamps.
- `action-combat.v2.json` — normal-distribution damage, d100 crits,
  stamina/cooldown state updates, interleaved duel steps.
- `balanced-loot-100-sim.v2.json` — the 40h loot preset with true
  simulated progression: state `level` increments on threshold
  outcomes, quest source (40% XP / 25% gold), `sell_all_items`
  vendor step. 20 blocks (~4h) reach ~level 24 at seed 42.
- `factory-production.v2.json` — production chain composing
  machine entities (aggregate avg rate over active machines),
  scheduled process/assemble/ship events, a breakdown+repair event
  pair mutating entity state mid-run, and a subsystem contract.
- `emberdeep.v2.json` — roguelite attrition, *simplified to one act*:
  threat/power damage formulas with a per-run variance factor rolled
  on the first fight, camp heal, activity `steps` for the node
  sequence. Approximate win rates at 200 runs (seed 5): novice/0
  ~9%, average/0 ~15%, average/20 ~44%, expert/20 ~56%. Try:
  `lootloop-cli run fixtures/v2/presets/emberdeep.v2.json --seed 5 --runs 200`
