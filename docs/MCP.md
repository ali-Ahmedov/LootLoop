# LootLoop MCP server

`lootloop-mcp` is a stdio JSON-RPC (MCP) server exposing the
agent operation catalog (`docs/AGENT_INTERFACE.md`) as tools.
It is a separate binary from the desktop app and the CLI —
all three are clients of the same `lootloop-api` operations.

## Run

```text
cargo run -p lootloop-mcp
# env LOOTLOOP_AGENT_SESSIONS_DIR overrides ./lootloop-sessions
```

Protocol: newline-delimited JSON-RPC 2.0. Supports
`initialize`, `ping`, `tools/list`, `tools/call`;
notifications (no `id`) are ignored. Tool results carry both a
text content block and `structuredContent`.

## Tools

| Tool                      | Purpose                                                   |
| ------------------------- | --------------------------------------------------------- |
| `lootloop_validate`       | validate a project                                        |
| `lootloop_classify`       | evidence levels (never BALANCE_CERTIFIED from file alone) |
| `lootloop_run`            | seeded run (`runs>1` → multi-run report)                  |
| `lootloop_sweep`          | sweep one input variable                                  |
| `lootloop_solve`          | bisection goal-seek                                       |
| `lootloop_pareto`         | two-objective frontier (directions + constraint)          |
| `lootloop_explain`        | variable value + resolution trace                         |
| `lootloop_catalog`        | operation catalog                                         |
| `lootloop_propose_change` | auditable proposal (never mutates)                        |
| `lootloop_apply_change`   | apply; **requires `approved: true`**                      |
| `lootloop_reject_change`  | reject a proposal                                         |
| `lootloop_session_state`  | persisted session: version + audit trail                  |

## Sessions, persistence, concurrency

- Sessions are keyed by `session_id` and persisted as JSON in
  the sessions directory on every mutation (propose/apply/
  reject), so an agent session survives server restarts with
  proposals, approvals, and model-version references intact.
- Every session model has a content version (FNV-1a hash of the
  canonical project JSON). Propose/apply accept
  `expected_version`; a mismatch (e.g. the desktop edited the
  model meanwhile) is a structured version-conflict error —
  never a silent overwrite.
- Simulations execute against an immutable project snapshot;
  failed or cancelled runs cannot corrupt session state.

## Example session

```jsonc
// tools/call lootloop_propose_change
{"session_id": "s1", "project": {/* full project file */},
 "change": {"kind": "set_scenario_input", "scenario": "trading-week",
            "variable": "price_multiplier", "value": 1.15},
 "reason": "premium pricing experiment"}
// → structuredContent: {id, status: "proposed", validation, ...}

// tools/call lootloop_apply_change (without approval → error)
{"session_id": "s1", "change_id": "change-1", "approved": true}
// → {record (applied), version}
```
