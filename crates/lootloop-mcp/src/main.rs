use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;

use lootloop_api::agent::{AgentSession, ChangeKind, execute_operation, operation_catalog};
use lootloop_core::{CoreError, ProjectV2, Result};
use serde_json::{Value, json};

pub struct ServerState {
    sessions: HashMap<String, AgentSession>,
    store_dir: PathBuf,
}

impl ServerState {
    pub fn new(store_dir: PathBuf) -> Self {
        Self {
            sessions: HashMap::new(),
            store_dir,
        }
    }

    fn session_mut(
        &mut self,
        id: &str,
        project_value: Option<&Value>,
    ) -> Result<&mut AgentSession> {
        if !self.sessions.contains_key(id) {
            match AgentSession::load_from_dir(&self.store_dir, id) {
                Ok(session) => {
                    self.sessions.insert(id.to_string(), session);
                }
                Err(_) => {
                    let Some(project_value) = project_value else {
                        return Err(CoreError::Validation(format!(
                            "unknown session {id} and no project supplied"
                        )));
                    };
                    let text = project_value.to_string();
                    let project: ProjectV2 = lootloop_api::parse_project_v2(&text)?;
                    self.sessions
                        .insert(id.to_string(), AgentSession::with_id(id, project));
                }
            }
        }
        Ok(self.sessions.get_mut(id).expect("session just inserted"))
    }
}

fn tool_definitions() -> Value {
    let project_schema = json!({
        "type": "object",
        "description": "Full v2 project file ({schema_version, project})",
    });
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        let mut props = serde_json::Map::new();
        props.insert("project".to_string(), project_schema.clone());
        for (key, value) in properties.as_object().cloned().unwrap_or_default() {
            props.insert(key, value);
        }
        let mut required_list: Vec<Value> = vec![json!("project")];
        for key in required {
            required_list.push(json!(key));
        }
        json!({
            "name": name,
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": props,
                "required": required_list,
            },
        })
    };
    let string = json!({"type": "string"});
    let number = json!({"type": "number"});
    let mut propose_tool = tool(
        "lootloop_propose_change",
        "Propose an auditable model change (does not mutate the session model until applied)",
        json!({
            "session_id": string, "change": {}, "reason": string, "expected_version": string,
        }),
        &["change"],
    );
    propose_tool["description"] = json!(
        "Propose an auditable model change (does not mutate the session model until applied)"
    );
    json!([
        tool(
            "lootloop_validate",
            "Validate a v2 project file",
            json!({}),
            &[]
        ),
        tool(
            "lootloop_classify",
            "Evidence-based validation levels for a project",
            json!({}),
            &[]
        ),
        tool(
            "lootloop_run",
            "Run a seeded scenario (optionally multi-run via runs>1)",
            json!({
                "scenario": string, "seed": {"type": "integer"}, "runs": {"type": "integer"},
            }),
            &[]
        ),
        tool(
            "lootloop_sweep",
            "Sweep one input variable over values",
            json!({
                "variable": string, "values": string, "seed": {"type": "integer"}, "scenario": string,
            }),
            &["variable", "values"]
        ),
        tool(
            "lootloop_solve",
            "Goal-seek an input variable for a target tracked statistic",
            json!({
                "variable": string, "track": string, "lo": number, "hi": number, "target": number,
                "tolerance": number, "seed": {"type": "integer"}, "scenario": string,
            }),
            &["variable", "track", "lo", "hi", "target"]
        ),
        tool(
            "lootloop_pareto",
            "Pareto frontier over two input variables",
            json!({
                "variable1": string, "values1": string, "variable2": string, "values2": string,
                "track1": string, "track2": string, "min1": {"type": "boolean"}, "min2": {"type": "boolean"},
                "max_obj2": number, "seed": {"type": "integer"}, "scenario": string,
            }),
            &[
                "variable1",
                "values1",
                "variable2",
                "values2",
                "track1",
                "track2"
            ]
        ),
        tool(
            "lootloop_explain",
            "Explain a variable: value plus dependency resolution trace",
            json!({
                "variable": string, "scenario": string,
            }),
            &["variable"]
        ),
        tool(
            "lootloop_catalog",
            "List agent operations with their contracts",
            json!({}),
            &[]
        ),
        propose_tool,
        tool(
            "lootloop_apply_change",
            "Apply a proposed change; requires approved=true",
            json!({
                "session_id": string, "change_id": string, "approved": {"type": "boolean"}, "expected_version": string,
            }),
            &["session_id", "change_id", "approved"]
        ),
        tool(
            "lootloop_reject_change",
            "Reject a proposed change",
            json!({
                "session_id": string, "change_id": string,
            }),
            &["session_id", "change_id"]
        ),
        tool(
            "lootloop_session_state",
            "Read persisted session: model version, changes audit trail",
            json!({
                "session_id": string,
            }),
            &["session_id"]
        ),
    ])
}

fn parse_project(value: &Value) -> Result<ProjectV2> {
    let text = value.to_string();
    lootloop_api::parse_project_v2(&text)
}

fn tool_success(result: Value) -> Value {
    json!({
        "content": [{"type": "text", "text": result.to_string()}],
        "structuredContent": result,
        "isError": false,
    })
}

fn tool_error(message: &str) -> Value {
    json!({
        "content": [{"type": "text", "text": message}],
        "isError": true,
    })
}

fn call_tool(state: &mut ServerState, name: &str, arguments: &Value) -> Value {
    let run = |state: &mut ServerState| -> Result<Value> {
        let store_dir = state.store_dir.clone();
        match name {
            "lootloop_catalog" => Ok(operation_catalog()),
            "lootloop_validate" | "lootloop_classify" | "lootloop_run" | "lootloop_sweep"
            | "lootloop_solve" | "lootloop_pareto" | "lootloop_explain" => {
                let project_value = arguments.get("project").ok_or_else(|| {
                    CoreError::Validation("tool requires field \"project\"".to_string())
                })?;
                let project = parse_project(project_value)?;
                let mut operation = serde_json::Map::new();
                let op_name = name.strip_prefix("lootloop_").unwrap_or(name);
                operation.insert("op".to_string(), json!(op_name));
                if let Some(object) = arguments.as_object() {
                    for (key, value) in object {
                        if key != "project" {
                            operation.insert(key.clone(), value.clone());
                        }
                    }
                }
                execute_operation(&project, &Value::Object(operation))
            }
            "lootloop_propose_change" => {
                let session_id = arguments
                    .get("session_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("default")
                    .to_string();
                let change_value = arguments.get("change").ok_or_else(|| {
                    CoreError::Validation("propose requires field \"change\"".to_string())
                })?;
                let kind: ChangeKind = serde_json::from_value(change_value.clone())
                    .map_err(|e| CoreError::Validation(e.to_string()))?;
                let reason = arguments
                    .get("reason")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let expected = arguments.get("expected_version").and_then(|v| v.as_str());
                let record = {
                    let session = state.session_mut(&session_id, arguments.get("project"))?;
                    let record = session.propose(kind, reason, expected)?;
                    session.save_to_dir(&store_dir)?;
                    record
                };
                Ok(serde_json::to_value(&record).unwrap_or(Value::Null))
            }
            "lootloop_apply_change" => {
                if arguments.get("approved").and_then(|v| v.as_bool()) != Some(true) {
                    return Err(CoreError::Validation(
                        "apply requires explicit approval (approved=true)".to_string(),
                    ));
                }
                let session_id = arguments
                    .get("session_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| CoreError::Validation("apply requires session_id".to_string()))?
                    .to_string();
                let change_id = arguments
                    .get("change_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| CoreError::Validation("apply requires change_id".to_string()))?
                    .to_string();
                let expected = arguments.get("expected_version").and_then(|v| v.as_str());
                let (record, version) = {
                    let session = state.session_mut(&session_id, arguments.get("project"))?;
                    let record = session.apply(&change_id, expected)?;
                    session.save_to_dir(&store_dir)?;
                    let version = session.version();
                    (record, version)
                };
                Ok(json!({"record": record, "version": version}))
            }
            "lootloop_reject_change" => {
                let session_id = arguments
                    .get("session_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| CoreError::Validation("reject requires session_id".to_string()))?
                    .to_string();
                let change_id = arguments
                    .get("change_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| CoreError::Validation("reject requires change_id".to_string()))?
                    .to_string();
                let record = {
                    let session = state.session_mut(&session_id, arguments.get("project"))?;
                    let record = session.reject(&change_id, None)?;
                    session.save_to_dir(&store_dir)?;
                    record
                };
                Ok(serde_json::to_value(&record).unwrap_or(Value::Null))
            }
            "lootloop_session_state" => {
                let session_id = arguments
                    .get("session_id")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| {
                        CoreError::Validation("session_state requires session_id".to_string())
                    })?
                    .to_string();
                let session = state.session_mut(&session_id, arguments.get("project"))?;
                Ok(json!({
                    "id": session.id(),
                    "version": session.version(),
                    "changes": session.changes(),
                    "project": session.project(),
                }))
            }
            other => Err(CoreError::Validation(format!("unknown tool {other}"))),
        }
    };
    match run(state) {
        Ok(result) => tool_success(result),
        Err(error) => tool_error(&error.to_string()),
    }
}

pub fn handle_message(state: &mut ServerState, message: &Value) -> Option<Value> {
    let method = message.get("method").and_then(|v| v.as_str())?;
    let _ = message.get("id")?;
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result: std::result::Result<Value, (i32, String)> = match method {
        "initialize" => Ok(json!({
            "protocolVersion": params.get("protocolVersion").cloned().unwrap_or_else(|| json!("2024-11-05")),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "lootloop-mcp", "version": env!("CARGO_PKG_VERSION")},
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_definitions()})),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            Ok(call_tool(state, &name, &arguments))
        }
        other => Err((-32601, format!("method not found: {other}"))),
    };
    match result {
        Ok(value) => Some(json!({"jsonrpc": "2.0", "id": id, "result": value})),
        Err((code, text)) => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": code, "message": text},
        })),
    }
}

fn main() {
    let store_dir = std::env::var("LOOTLOOP_AGENT_SESSIONS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("lootloop-sessions"));
    let mut state = ServerState::new(store_dir);
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(message) => handle_message(&mut state, &message),
            Err(error) => Some(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {"code": -32700, "message": format!("parse error: {error}")},
            })),
        };
        if let Some(response) = response {
            let _ = writeln!(stdout, "{response}");
            let _ = stdout.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn external() -> Value {
        serde_json::from_str(include_str!(
            "../../../benchmarks/external-validation/multi-location.v2.json"
        ))
        .unwrap()
    }

    fn call(state: &mut ServerState, name: &str, arguments: Value) -> Value {
        let message = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        });
        handle_message(state, &message).unwrap()["result"].clone()
    }

    #[test]
    fn handshake_and_tool_list() {
        let mut state = ServerState::new(std::env::temp_dir().join("lootloop-mcp-test-hs"));
        let init = handle_message(
            &mut state,
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05"}}),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], json!("lootloop-mcp"));
        let tools = handle_message(
            &mut state,
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        )
        .unwrap();
        let names: Vec<&str> = tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"lootloop_run"));
        assert!(names.contains(&"lootloop_propose_change"));
        assert!(names.contains(&"lootloop_apply_change"));
        assert!(
            handle_message(
                &mut state,
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            )
            .is_none()
        );
    }

    #[test]
    fn propose_apply_requires_approval_and_persists() {
        let dir = std::env::temp_dir().join("lootloop-mcp-test-sessions");
        let _ = std::fs::remove_dir_all(&dir);
        let mut state = ServerState::new(dir.clone());
        let proposed = call(
            &mut state,
            "lootloop_propose_change",
            json!({
                "session_id": "s1",
                "project": external(),
                "change": {"kind": "set_scenario_input", "scenario": "trading-week", "variable": "price_multiplier", "value": 1.15},
                "reason": "premium test",
            }),
        );
        assert_eq!(proposed["isError"], json!(false));
        let record = &proposed["structuredContent"];
        assert_eq!(record["status"], json!("proposed"));
        let change_id = record["id"].as_str().unwrap().to_string();

        let denied = call(
            &mut state,
            "lootloop_apply_change",
            json!({"session_id": "s1", "change_id": change_id}),
        );
        assert_eq!(denied["isError"], json!(true));

        let applied = call(
            &mut state,
            "lootloop_apply_change",
            json!({"session_id": "s1", "change_id": change_id, "approved": true}),
        );
        assert_eq!(applied["isError"], json!(false), "{applied}");

        let mut restarted = ServerState::new(dir.clone());
        let restored = call(
            &mut restarted,
            "lootloop_session_state",
            json!({"session_id": "s1"}),
        );
        assert_eq!(restored["isError"], json!(false), "{restored}");
        assert_eq!(
            restored["structuredContent"]["changes"][0]["status"],
            json!("applied")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
