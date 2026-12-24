# lootloop-api — public contracts

Versioned JSON contracts between LootLoop clients (desktop UI now; CLI/MCP
later) and the Rust engine. This crate owns the wire format only.
No UI, Tauri, or persistence dependencies.

## Wire format (schema version 1)

Every payload is an envelope:

```json
{ "schema_version": 1, "data": { "message": "hello" } }
```

- `schema_version` (integer, required): contract version of `data`.
- `data`: the payload of the specific operation.

Errors are structured and stable:

```json
{ "code": "validation", "message": "bad weight" }
```

`code` is one of `validation`, `unsupported`, `internal`
(`snake_case` strings, part of the contract). `message` is human-readable
detail and may change without a version bump — clients must branch on
`code`, never on `message` text.

## Simulation payloads (LL-011)

Request (`SimulationApiRequest`): `source_id` (reward source), `seed`,
`iterations`. Response: envelope whose `data` is the engine
`SimulationResult` — seed/iterations metadata, per-outcome and per-item
`observed_probability` / `observed_expected_quantity` estimates (never
exact claims), attempt counts, quantity totals, and total grants.
Unknown source, invalid project, and zero iterations return structured
`validation` errors (branch on `code`, not message text).

## Project files

Exported project files are enveloped for versioning:
`{"schema_version":1,"project":{...}}`. Import accepts that envelope
(required form for new exports) and, for pre-envelope development files,
a bare project object with no `schema_version` key. Any other
`schema_version` value is rejected loudly. Breaking project-shape
changes bump the file schema version and widen acceptance only during
migration, mirroring the API envelope policy below.

## Parsing rule

Always enter through the checked parser, never bare deserialization:

```rust
let envelope = ApiEnvelope::<ContractPing>::from_json_str(json)?;
```

Malformed JSON yields a `validation` error; a `schema_version` outside the
supported range (`MIN_SUPPORTED_SCHEMA_VERSION..=MAX_SUPPORTED_SCHEMA_VERSION`)
yields an `unsupported` error. Version enforcement is therefore not
opt-in: unversioned or future payloads fail loudly at the boundary.

## Compatibility policy

- Additive changes inside a version: none yet — treat every field/type
  change as breaking until payload types exist.
- Breaking wire changes bump `CURRENT_SCHEMA_VERSION` and widen the
  supported range during migration; old versions are dropped only when
  the range moves.
- Receivers ignore unknown JSON fields within a supported version
  (serde default); senders must not rely on that for new required data.
- `CoreError` (engine) maps to `ApiError` codes by variant
  (`Validation`→`validation`, `Unsupported`→`unsupported`,
  `Internal`→`internal`); new engine variants must extend both enums
  and this document in the same change.
