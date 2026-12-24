# Contributing to LootLoop

Thanks for helping build correct, predictable loot-balancing tools.
This repository is developed in a workspace layout where the core team's
agent rulebooks live outside this repo. Contributors clone just this
repository and follow this file plus `README.md` — no workspace files
are required to build or contribute.

## Setup

Follow the prerequisites and commands in `README.md` (Development).
Verify your environment before changing code:

```powershell
npm install
npm run format:check
npm run typecheck
npm test
npm run build
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

All of the above must pass before a change is ready for review.

## Workflow

- `main` is always verified. Never commit directly to it.
- One branch per milestone or risky change (`milestone/<n>-<slug>`,
  `feat/LL-<id>-<slug>`, `fix/<slug>`), merged sequentially after review
  and green checks. Release preparation uses a `release/<version>`
  branch merged to `main` before tagging. Delete branches after merging.
- Commits: `type(scope): summary` (e.g. `feat(LL-010): seeded simulation`).
  Keep each commit to one verifiable unit.
- Never push, tag, or publish a release without maintainer approval.

## Code rules that matter most

- Correctness first: exact probabilities and Monte Carlo estimates are
  never conflated; seeded simulations must be reproducible.
- Rust core (`crates/lootloop-core`) stays independent of Tauri, UI, and
  persistence. Public contracts live in `crates/lootloop-api`.
- No business logic duplicated in React/TypeScript: validate at
  boundaries, keep logic in the engine.
- No code comments. Express intent with names, types, and tests; only a
  tiny top-of-file dev note when absolutely necessary justifies an
  exception. Put rationale in docs/changelog instead.
- Every feature ships tests (unit, boundary/invalid-input, and
  serialization where applicable). Never weaken tests to pass.

## Reporting issues

Include: LootLoop version/commit, Windows version, steps to reproduce,
the exported project JSON if relevant, and what you expected vs saw.
For suspected security issues, see `SECURITY.md` instead of a public issue.
