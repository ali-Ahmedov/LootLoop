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
