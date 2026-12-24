# Changelog

All notable changes to LootLoop are documented here.
Format follows Keep a Changelog; versioning is SemVer (tags from v0.1.0).

## [Unreleased]

### Added

- Universal RNG model engine (v2): safe formula engine with curves,
  variables (input/derived/state), chance/range/dice/table sources,
  nested triggers, state updates and resets, scenarios with profiles
  and stop conditions, exact probabilities/expected values with
  explicit unsupported reporting (Goals 1–4).
- Balance analysis for v2: tracked samples, percentiles, sweeps,
  statistic assertions, multi-seed repeated runs, exact+simulation
  scenario reports (Goal 5).
- `lootloop-cli`: run/report/exact/sweep/validate/migrate/schema and
  `--version` commands over v2 project files, with documented exit
  codes and a published JSON schema (Goal 6).
- Genre presets (RPG grind, gacha pity, looter shooter) using only
  the public v2 model (Goal 7).
- Desktop V2 scenarios panel: bundled preset loader with
  plain-language descriptions, validate, scenario selector, seeded
  and multi-run execution, plain-language results summary (Goal 8
  groundwork). Tauri commands for v2 validate/run/migrate.
- v1-to-v2 project migration in the API and CLI (id sanitization,
  draws-range preservation, runnable default scenarios).

### Fixed

- Formula `clamp` inverted-bounds panic, step-curve knot values,
  skipped-attempt `on: attempt` updates, scenario duration minimum,
  exact-query state-default leaks and unchecked range bounds,
  range-roll overflow at extreme bounds, variable min/max/options
  enforcement, CLI validation exit codes, Tauri runs bounds, and
  frontend seed validation (independent review fixes).

## [0.1.0] - 2026-12-24

### Added

- Repository foundation: Tauri 2 + React/TypeScript/Vite desktop shell
  with navigation, empty states, and notice handling (LL-001, LL-014).
- Deterministic Rust engine crate `lootloop-core`: project domain model,
  structured project validation, executable selection semantics for
  weighted, independent-roll, and multiple-selection mechanics,
  seeded SplitMix64 RNG (LL-002, LL-005–LL-008, LL-010).
- Exact probability and expected-quantity calculations with explicit
  unsupported-case reporting (LL-009).
- Balance assertions (exact-first PASS/FAIL/UNSUPPORTED) and
  two-configuration comparison with regression detection (LL-012, LL-013).
- Versioned public API contracts (`lootloop-api`) including the
  simulation API over checked JSON envelopes (LL-003, LL-011).
- CI pipeline on Windows runners: Rust fmt/clippy/tests/audit and
  frontend format/typecheck/build (LL-004).
- Project and loot-table editor with JSON export/import (LL-015, LL-019),
  simulation interface with exact probabilities shown separately from
  estimates (LL-016), assertion and comparison interfaces (LL-017),
  SQLite project persistence (LL-018), and simulation report export
  (LL-020). Bundled preset projects, one per selection mechanic (LL-021).
- Windows x64 NSIS installer packaging (LL-022); MSI bundle deferred
  until its elevated install path is verified.
- Open-source release documentation: MIT license, contributing guide,
  security/privacy notes, and maintainer release checklist (LL-024).
