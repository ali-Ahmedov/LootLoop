# v2 fixtures

Hand-written v2 project files used as executable specification cases
and tests. All of them parse with `lootloop-cli validate` and run with
`lootloop-cli run`/`report`; expected values are stated in
`agents/SPECIFICATION_V2.md` §9 (outside this repo).

| File | Demonstrates |
|---|---|
| `01-xp-drop.v2.json` | chance → nested integer range adding XP to state |
| `02-sale-price.v2.json` | item property formulas and literal properties |
| `03-loot-table.v2.json` | weighted-single table source (v1 classic boss migrated) |
| `04-d20-check.v2.json` | dice source, target success, criticals, profile inputs |
| `05-pity.v2.json` | state counter + derived chance soft/hard pity |
| `presets/rpg-grind.v2.json` | curves, derived values, profiles, stop conditions |
| `presets/gacha-pity.v2.json` | pull counting, currency state, update rules |
| `presets/looter-shooter.v2.json` | table + independent + dice sources together |

The JSON schema for these files is printed by
`lootloop-cli schema` (source: `crates/lootloop-cli/assets/schema-v2.json`).
V1 compatibility fixtures live in `../v1/`.
