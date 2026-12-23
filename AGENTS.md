# LootLoop — agent rules (inner repo loader)

Canonical rules live one level up in `../agents/` (workspace layout). This
loader duplicates the mandatory core because upward discovery from this
repo is UNVERIFIED (see `../agents/README.md`); on conflict, the workspace
root `../AGENTS.md` wins.

## Non-negotiables

1. Priorities: correctness → math accuracy → determinism → consistent
   contracts → maintainability → usability → visuals. Smallest correct
   implementation wins.
2. Before any task: read your LL entry in `../agents/PROJECT_BOARD.md` and
   the triggered rulebooks in `../agents/rulebooks/` + the index in
   `../AGENTS.md`. One READY task at a time; REVIEW before DONE; branch per
   milestone/risky change (`milestone/<n>-<slug>`, `feat/LL-xxx-<slug>`),
   never commit directly to `main`.
3. Evidence gate: never claim a build/test/result you did not execute here.
   Cite commands and outputs; label the rest UNKNOWN/UNVERIFIED.
4. No comments in code (any language); only a tiny top-of-file dev note when
   very necessary. Decisions go to `../agents/SPECIFICATION.md`, ADRs, and
   board notes — functional directives (e.g. `@ts-expect-error`) excepted.
5. Note everything in the kanban: dated entries in
   `../agents/PROJECT_BOARD.md` + visual board sync, same session.
6. No new dependencies, deferred features (MCP/cloud/accounts/scripting/
   pity/node editor/non-Windows), or architecture changes without approval.

## Commands in this repo (once installed)

- Frontend: `npm install`, `npm run build`, `npm run typecheck`, `npm run tauri dev`
- Rust workspace: `cargo check --workspace`, `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets`, `cargo test --workspace`
- Kanban visual board + agent CLI: `../agents/kanban/` (`python board.py ...`)

If `../agents/` is missing (standalone clone), say so explicitly — rules
are not present in this repo by design yet; do not invent them.
