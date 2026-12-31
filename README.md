# LootLoop

Offline-first desktop application for designing, simulating, testing, and
comparing game loot systems — exact probabilities where mathematically
supported and seeded, reproducible Monte Carlo estimates elsewhere, in a
deterministic Rust engine.

**Status:** feature-complete for the v0.1.0 core scope (editor, exact and
seeded-simulation balance testing, SQLite persistence, Windows installer);
first tagged release pending. Bundled presets live in `public/presets/`.

**Stack:** Tauri 2 · React + TypeScript + Vite · Rust core ·
SQLite (application layer) · versioned JSON contracts · Windows 10/11 x64 first.

**License:** MIT — see `LICENSE`.

## Development

Prerequisites (Windows): Rust with the MSVC toolchain (rustup, default
`stable-x86_64-pc-windows-msvc`), Microsoft C++ Build Tools with
"Desktop development with C++", WebView2, Node.js LTS, Git.

```powershell
npm install
npm run tauri dev        # desktop app in development mode
npm run build            # frontend production build (tsc + vite)
npm test
npm run typecheck
npm run format:check
cargo check --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run tauri build    # release exe in target/release + NSIS installer in target/release/bundle/nsis/
```

Rust workspace members: `src-tauri` (desktop shell), `crates/lootloop-core`
(independent deterministic engine), and `crates/lootloop-api` (versioned
public contracts). A developer with the prerequisites above can build
and run everything from source with the commands here.

## CLI (v2 projects)

`crates/lootloop-cli` provides a standalone CLI over the same engine as
the desktop app; the same project file and seed give the same results.
Build it with `cargo build -p lootloop-cli` (binary:
`target/debug/lootloop-cli.exe`, or `target/release/` for release builds).

```
lootloop-cli run <project.v2.json> [--scenario ID] [--seed N] [--runs N] [--out FILE]
lootloop-cli report <project.v2.json> [--scenario ID] [--seed N] [--runs N] [--out FILE]
lootloop-cli exact <project.v2.json> [--scenario ID] [--item ITEM_ID] [--expected | --attempts]
lootloop-cli sweep <project.v2.json> --var NAME --values V1,V2,... [--scenario ID] [--seed N] [--out FILE]
lootloop-cli solve <project.v2.json> --var NAME --track NAME --lo A --hi B --target T [--stat percentile|mean] [--percentile P] [--tol T] [--evals N] [--scenario ID] [--seed N] [--out FILE]
lootloop-cli pareto <project.v2.json> --var1 NAME --values1 V1,V2,... --var2 NAME --values2 V1,V2,... --track1 NAME --track2 NAME [--scenario ID] [--seed N] [--out FILE]
lootloop-cli assert <project.v2.json> [--scenario ID] [--seed N] [--stat percentile|mean] [--percentile P] [--op at-least|at-most|near --expected X] [--tolerance T] [--out FILE]
lootloop-cli compare <a.v2.json> <b.v2.json> [--scenario ID] [--seed N] [--out FILE]
lootloop-cli validate <project.v2.json>
lootloop-cli classify <project.v2.json>
lootloop-cli explain <project.v2.json> --var NAME [--scenario ID]
lootloop-cli migrate <project.v1.json> [--out FILE]
lootloop-cli schema
lootloop-cli --version
```

`exact` without `--item` prints the exact success probability of the
scenario's entry source; with `--item` it prints that item's exact
probability (table sources); `--expected` switches the value to the
exact expected roll value, or with `--item` the exact expected quantity
per attempt; `--attempts` (chance sources, no `--item`) prints the exact
expected attempts to first success. `assert` checks a statistic of the
tracked variable (exit `7` when the check fails); without `--op`/`--expected`
it runs the project's bundled `assertions` instead. `report` combines the exact result (or an explicit
unsupported marker) with a seeded simulation (`--runs N` repeats it over
consecutive seeds and aggregates mean grants). `migrate` converts a
v1 project file to v2 (pretty JSON to stdout, or to `--out FILE`).

Successful commands print one JSON object to stdout (`--out FILE` on
`run`/`report`/`sweep`/`migrate` writes the JSON to a file instead and
prints a short confirmation). Any command accepts `--json-errors` to
print machine-readable errors (`{"ok":false,"code":N,"error":"…"}` on
stderr) instead of plain text. Exit codes: `0` ok,
`2` usage error, `3` IO error, `4` validation/parse error, `5` runtime
error, `6` exact probability unsupported for this source, `7` assertion
failed, `8` cancelled (Ctrl-C during `run`/`report`; `run` prints the
partial report). Example project
files (the five specification worked cases plus genre presets) live in
`fixtures/v2/`; `lootloop-cli schema` prints the v2 JSON schema.

## Privacy & security

LootLoop is offline-first: no accounts, telemetry, analytics, or external
network calls. Project data stays in a local SQLite database (plus JSON files you
explicitly export/import) and survives uninstallation. See `SECURITY.md`
for vulnerability reporting and details.

## Documentation

- `CONTRIBUTING.md` — workflow, branch/commit rules, code standards
- `CHANGELOG.md` — what changed per version
- `SECURITY.md` — security and privacy posture
- `docs/RELEASE.md` — maintainer release checklist (build, checksums, tag)
- `docs/API.md` — v2 project format field reference (see also
  `lootloop-cli schema` for the machine-readable JSON schema)
