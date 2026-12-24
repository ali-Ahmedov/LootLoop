# Changelog

All notable changes to LootLoop are documented here.
Format follows Keep a Changelog; versioning is SemVer (tags from v0.1.0).

## [Unreleased]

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
