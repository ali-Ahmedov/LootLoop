# LootLoop

Offline-first desktop application for designing, simulating, testing, and
comparing game loot systems — exact probabilities where mathematically
supported and seeded, reproducible Monte Carlo estimates elsewhere, in a
deterministic Rust engine.

**Status:** pre-alpha. Project foundation (LL-001) in progress; no release yet.

**Planned stack:** Tauri 2 · React + TypeScript + Vite · Rust core ·
SQLite (application layer) · versioned JSON contracts · Windows 10/11 x64 first.

**Planned license:** MIT (license file to be added with the open-source
release documentation).

## Development

Prerequisites (Windows): Rust with the MSVC toolchain (rustup, default
`stable-x86_64-pc-windows-msvc`), Microsoft C++ Build Tools with
"Desktop development with C++", WebView2, Node.js LTS, Git.

```powershell
npm install
npm run tauri dev        # desktop app in development mode
npm run build            # frontend production build (tsc + vite)
npm run typecheck
npm run format:check
cargo check --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

Rust workspace root members: `src-tauri` today; the engine crate
`lootloop-core` joins as an independent member in LL-002 (see the project
board in the workspace `agents/` folder while that layout applies).
