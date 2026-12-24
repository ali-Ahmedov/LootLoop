# Bundled presets

Example projects shipped with the app, one per selection mechanic.
Names inside these files (bosses, swords, arenas) are example fixture
content for the presets themselves — the engine stays fully generic and
hardcodes no game-specific names; preset data is validated by the same
project validation as user projects (Rust integration test in
`crates/lootloop-core/tests/presets.rs` and the frontend preset test).

Files are enveloped project files (`{"schema_version": 1, "project": …}`),
loadable from the Projects panel preset loader.
