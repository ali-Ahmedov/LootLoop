use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use lootloop_core::{CoreError, FormulaValue, ProjectV2, Result};

use crate::model_v2::{
    classify_project, explain_variable, pareto_frontier, parse_project_v2, scenario_report,
    solve_for_target, validate_project_v2,
};

pub fn operation_catalog() -> JsonValue {
    let op = |id: &str, mutates: bool, executes: bool, cancellable: bool| {
        serde_json::json!({
            "id": id,
            "mutates_model": mutates,
            "executes_simulation": executes,
            "cancellable": cancellable,
            "deterministic": true,
            "requires_confirmation": mutates,
            "auditable": true,
        })
    };
    serde_json::json!({
        "ok": true,
        "command": "agent_catalog",
        "operations": [
            op("validate", false, false, false),
            op("classify", false, false, false),
            op("explain", false, false, false),
            op("run", false, true, true),
            op("report", false, true, true),
            op("sweep", false, true, true),
            op("solve", false, true, false),
            op("pareto", false, true, false),
            op("propose_change", true, false, false),
            op("apply_change", true, false, false),
            op("reject_change", true, false, false),
        ],
        "error_schema": {
            "error": "string",
            "code": "validation | unsupported | runtime",
        },
    })
}

pub fn execute_operation(project: &ProjectV2, operation: &JsonValue) -> Result<JsonValue> {
    let name = operation
        .get("op")
        .and_then(|value| value.as_str())
        .ok_or_else(|| {
            CoreError::Validation("operation requires string field \"op\"".to_string())
        })?;
    let scenario = |id: Option<&str>| -> Result<lootloop_core::ScenarioDef> {
        let found = match id {
            Some(id) => project.scenarios.iter().find(|s| s.id == id),
            None => project.scenarios.first(),
        };
        found.cloned().ok_or_else(|| {
            CoreError::Validation(format!("unknown scenario {}", id.unwrap_or("(first)")))
        })
    };
    let number = |key: &str, default: f64| -> Result<f64> {
        match operation.get(key) {
            None => Ok(default),
            Some(value) => value.as_f64().ok_or_else(|| {
                CoreError::Validation(format!("operation field {key} must be a number"))
            }),
        }
    };
    let text = |key: &str| -> Result<String> {
        operation
            .get(key)
            .and_then(|value| value.as_str())
            .map(str::to_string)
            .ok_or_else(|| CoreError::Validation(format!("operation requires string field {key}")))
    };
    match name {
        "validate" => validate_project_v2(project),
        "classify" => classify_project(project),
        "explain" => {
            let variable = text("variable")?;
            let scenario = scenario(operation.get("scenario").and_then(|v| v.as_str()))?;
            explain_variable(project, Some(&scenario), &variable)
        }
        "run" | "report" => {
            let scenario = scenario(operation.get("scenario").and_then(|v| v.as_str()))?;
            let seed = operation.get("seed").and_then(|v| v.as_u64()).unwrap_or(42);
            scenario_report(project, &scenario, seed)
        }
        "sweep" => {
            let variable = text("variable")?;
            let values_text = text("values")?;
            let mut values = Vec::new();
            for part in values_text.split(',') {
                values.push(
                    part.trim().parse::<f64>().map_err(|_| {
                        CoreError::Validation(format!("invalid sweep value {part}"))
                    })?,
                );
            }
            let scenario = scenario(operation.get("scenario").and_then(|v| v.as_str()))?;
            let curves = lootloop_core::curves_map(&project.curves)?;
            let rows = lootloop_core::run_sweep_with_entities(
                &project.sources,
                &scenario,
                &project.variables,
                &project.profiles,
                curves,
                &lootloop_core::SweepSpec {
                    variable,
                    values: values.iter().map(|v| FormulaValue::Num(*v)).collect(),
                    base_seed: operation.get("seed").and_then(|v| v.as_u64()).unwrap_or(42),
                },
                crate::model_v2::project_entity_instances(project),
            )?;
            Ok(serde_json::json!({
                "ok": true,
                "command": "sweep",
                "rows": rows.iter().map(|row| serde_json::json!({
                    "value": row.value,
                    "attempts_done": row.attempts_done,
                    "mean_sample": row.mean_sample,
                    "p50_sample": row.p50_sample,
                    "p90_sample": row.p90_sample,
                })).collect::<Vec<_>>(),
            }))
        }
        "solve" => {
            let scenario = scenario(operation.get("scenario").and_then(|v| v.as_str()))?;
            solve_for_target(
                project,
                &scenario,
                &text("variable")?,
                &text("track")?,
                number("lo", 0.0)?,
                number("hi", 1.0)?,
                number("target", 0.0)?,
                operation.get("percentile").and_then(|v| v.as_f64()),
                operation.get("seed").and_then(|v| v.as_u64()).unwrap_or(42),
                number("tolerance", 0.0)?,
                operation
                    .get("evals")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(24) as usize,
            )
        }
        "pareto" => {
            let scenario = scenario(operation.get("scenario").and_then(|v| v.as_str()))?;
            let parse_values = |key: &str| -> Result<Vec<f64>> {
                let text = text(key)?;
                text.split(',')
                    .map(|part| {
                        part.trim().parse::<f64>().map_err(|_| {
                            CoreError::Validation(format!("invalid {key} value {part}"))
                        })
                    })
                    .collect()
            };
            pareto_frontier(
                project,
                &scenario,
                &text("variable1")?,
                &parse_values("values1")?,
                &text("variable2")?,
                &parse_values("values2")?,
                &text("track1")?,
                &text("track2")?,
                operation
                    .get("min1")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                operation
                    .get("min2")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                operation.get("max_obj2").and_then(|v| v.as_f64()),
                operation.get("seed").and_then(|v| v.as_u64()).unwrap_or(42),
            )
        }
        other => Err(CoreError::Validation(format!("unknown operation {other}"))),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChangeKind {
    SetVariableDefault {
        variable: String,
        value: FormulaValue,
    },
    SetDerivedFormula {
        variable: String,
        formula: String,
    },
    SetScenarioInput {
        scenario: String,
        variable: String,
        value: FormulaValue,
    },
    SetSourceField {
        source: String,
        field: String,
        value: FormulaValue,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeRecord {
    pub id: String,
    pub kind: ChangeKind,
    pub target: String,
    pub previous: JsonValue,
    pub new_value: JsonValue,
    pub reason: String,
    pub validation: JsonValue,
    pub status: String,
}

pub struct AgentSession {
    project: ProjectV2,
    changes: Vec<ChangeRecord>,
    next_change: u64,
}

impl AgentSession {
    pub fn new(project: ProjectV2) -> Self {
        Self {
            project,
            changes: Vec::new(),
            next_change: 1,
        }
    }

    pub fn from_json(text: &str) -> Result<Self> {
        Ok(Self::new(parse_project_v2(text)?))
    }

    pub fn project(&self) -> &ProjectV2 {
        &self.project
    }

    pub fn changes(&self) -> &[ChangeRecord] {
        &self.changes
    }

    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::json!({
            "schema_version": 2,
            "project": self.project,
        })
        .to_string())
    }

    fn apply_kind(
        project: &mut ProjectV2,
        kind: &ChangeKind,
    ) -> Result<(String, JsonValue, JsonValue)> {
        match kind {
            ChangeKind::SetVariableDefault { variable, value } => {
                let def = project
                    .variables
                    .iter_mut()
                    .find(|v| &v.id == variable)
                    .ok_or_else(|| CoreError::Validation(format!("unknown variable {variable}")))?;
                let previous = serde_json::to_value(&def.default).unwrap_or(JsonValue::Null);
                def.default = Some(value.clone());
                Ok((
                    format!("variable {variable} default"),
                    previous,
                    serde_json::to_value(value).unwrap_or(JsonValue::Null),
                ))
            }
            ChangeKind::SetDerivedFormula { variable, formula } => {
                let def = project
                    .variables
                    .iter_mut()
                    .find(|v| &v.id == variable)
                    .ok_or_else(|| CoreError::Validation(format!("unknown variable {variable}")))?;
                let previous = serde_json::to_value(&def.formula).unwrap_or(JsonValue::Null);
                def.formula = Some(formula.clone());
                Ok((
                    format!("variable {variable} formula"),
                    previous,
                    serde_json::to_value(formula).unwrap_or(JsonValue::Null),
                ))
            }
            ChangeKind::SetScenarioInput {
                scenario,
                variable,
                value,
            } => {
                let found = project
                    .scenarios
                    .iter_mut()
                    .find(|s| &s.id == scenario)
                    .ok_or_else(|| CoreError::Validation(format!("unknown scenario {scenario}")))?;
                let previous = found
                    .inputs
                    .get(variable)
                    .cloned()
                    .map(|v| serde_json::to_value(v).unwrap_or(JsonValue::Null))
                    .unwrap_or(JsonValue::Null);
                found.inputs.insert(variable.clone(), value.clone());
                Ok((
                    format!("scenario {scenario} input {variable}"),
                    previous,
                    serde_json::to_value(value).unwrap_or(JsonValue::Null),
                ))
            }
            ChangeKind::SetSourceField {
                source,
                field,
                value,
            } => {
                let found = project
                    .sources
                    .iter_mut()
                    .find(|s| &s.id == source)
                    .ok_or_else(|| CoreError::Validation(format!("unknown source {source}")))?;
                let numeric = value.as_num().ok_or_else(|| {
                    CoreError::Validation("source field value must be numeric".to_string())
                })?;
                let slot = match field.as_str() {
                    "probability" => &mut found.probability,
                    "mean" => &mut found.mean,
                    "stddev" => &mut found.stddev,
                    "rate" => &mut found.rate,
                    "min" => &mut found.min,
                    "max" => &mut found.max,
                    other => {
                        return Err(CoreError::Validation(format!(
                            "unsupported source field {other}"
                        )));
                    }
                };
                let previous = serde_json::to_value(&*slot).unwrap_or(JsonValue::Null);
                *slot = Some(lootloop_core::FormulaOrValue::literal(numeric));
                Ok((
                    format!("source {source} {field}"),
                    previous,
                    serde_json::json!(numeric),
                ))
            }
        }
    }

    pub fn propose(&mut self, kind: ChangeKind, reason: &str) -> Result<ChangeRecord> {
        let mut candidate = self.project.clone();
        let (target, previous, new_value) = Self::apply_kind(&mut candidate, &kind)?;
        let validation = match validate_project_v2(&candidate) {
            Ok(_) => serde_json::json!({"valid": true, "errors": []}),
            Err(error) => serde_json::json!({"valid": false, "errors": [error.to_string()]}),
        };
        let record = ChangeRecord {
            id: format!("change-{}", self.next_change),
            kind,
            target,
            previous,
            new_value,
            reason: reason.to_string(),
            validation,
            status: "proposed".to_string(),
        };
        self.next_change += 1;
        self.changes.push(record.clone());
        Ok(record)
    }

    pub fn apply(&mut self, change_id: &str) -> Result<ChangeRecord> {
        let index = self
            .changes
            .iter()
            .position(|c| c.id == change_id)
            .ok_or_else(|| CoreError::Validation(format!("unknown change {change_id}")))?;
        if self.changes[index].status != "proposed" {
            return Err(CoreError::Validation(format!(
                "change {change_id} is {} (only proposed changes can be applied)",
                self.changes[index].status
            )));
        }
        let kind = self.changes[index].kind.clone();
        let mut candidate = self.project.clone();
        Self::apply_kind(&mut candidate, &kind)?;
        validate_project_v2(&candidate)?;
        self.project = candidate;
        self.changes[index].status = "applied".to_string();
        Ok(self.changes[index].clone())
    }

    pub fn reject(&mut self, change_id: &str) -> Result<ChangeRecord> {
        let index = self
            .changes
            .iter()
            .position(|c| c.id == change_id)
            .ok_or_else(|| CoreError::Validation(format!("unknown change {change_id}")))?;
        if self.changes[index].status != "proposed" {
            return Err(CoreError::Validation(format!(
                "change {change_id} is {} (only proposed changes can be rejected)",
                self.changes[index].status
            )));
        }
        self.changes[index].status = "rejected".to_string();
        Ok(self.changes[index].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTERNAL: &str =
        include_str!("../../../benchmarks/external-validation/multi-location.v2.json");

    #[test]
    fn proposal_does_not_mutate_until_applied() {
        let mut session = AgentSession::from_json(EXTERNAL).unwrap();
        let record = session
            .propose(
                ChangeKind::SetScenarioInput {
                    scenario: "trading-week".to_string(),
                    variable: "price_multiplier".to_string(),
                    value: FormulaValue::Num(1.15),
                },
                "test premium pricing",
            )
            .unwrap();
        assert_eq!(record.status, "proposed");
        assert_eq!(record.validation["valid"], serde_json::json!(true));
        assert_eq!(session.project().scenarios[0].inputs.len(), 0);
        let applied = session.apply(&record.id).unwrap();
        assert_eq!(applied.status, "applied");
        assert_eq!(
            session.project().scenarios[0].inputs["price_multiplier"],
            FormulaValue::Num(1.15)
        );
        assert!(session.apply(&record.id).is_err());
    }

    #[test]
    fn invalid_proposal_is_recorded_not_applied() {
        let mut session = AgentSession::from_json(EXTERNAL).unwrap();
        let record = session
            .propose(
                ChangeKind::SetDerivedFormula {
                    variable: "demand_mean".to_string(),
                    formula: "missing_var * 2".to_string(),
                },
                "broken formula",
            )
            .unwrap();
        assert_eq!(record.validation["valid"], serde_json::json!(false));
        assert!(session.apply(&record.id).is_err());
        let rejected = session.reject(&record.id).unwrap();
        assert_eq!(rejected.status, "rejected");
    }

    #[test]
    fn end_to_end_propose_apply_compare() {
        let mut session = AgentSession::from_json(EXTERNAL).unwrap();
        let baseline = execute_operation(
            session.project(),
            &serde_json::json!({"op": "run", "scenario": "trading-week", "seed": 42}),
        )
        .unwrap();
        let baseline_cash = baseline["final_state"]["cash"].as_f64().unwrap();
        let record = session
            .propose(
                ChangeKind::SetScenarioInput {
                    scenario: "trading-week".to_string(),
                    variable: "price_multiplier".to_string(),
                    value: FormulaValue::Num(1.15),
                },
                "premium pricing experiment",
            )
            .unwrap();
        assert_eq!(record.validation["valid"], serde_json::json!(true));
        session.apply(&record.id).unwrap();
        let candidate = execute_operation(
            session.project(),
            &serde_json::json!({"op": "run", "scenario": "trading-week", "seed": 42}),
        )
        .unwrap();
        let candidate_cash = candidate["final_state"]["cash"].as_f64().unwrap();
        assert_ne!(baseline_cash, candidate_cash);
        assert_eq!(session.changes().len(), 1);
        assert_eq!(session.changes()[0].status, "applied");
        assert_eq!(session.changes()[0].reason, "premium pricing experiment");
        let _ = session.to_json().unwrap();
    }

    #[test]
    fn execute_operations_against_engine() {
        let project = parse_project_v2(EXTERNAL).unwrap();
        let catalog = operation_catalog();
        assert!(catalog["operations"].as_array().unwrap().len() >= 10);
        let validated =
            execute_operation(&project, &serde_json::json!({"op": "validate"})).unwrap();
        assert_eq!(validated["ok"], serde_json::json!(true));
        let ran = execute_operation(
            &project,
            &serde_json::json!({"op": "run", "scenario": "trading-week", "seed": 42}),
        )
        .unwrap();
        assert!(ran["final_state"]["cash"].as_f64().is_some());
        let explained = execute_operation(
            &project,
            &serde_json::json!({"op": "explain", "variable": "demand_mean", "scenario": "trading-week"}),
        )
        .unwrap();
        assert!(
            explained["resolutions"]
                .as_array()
                .is_some_and(|r| !r.is_empty())
        );
        assert!(execute_operation(&project, &serde_json::json!({"op": "nope"})).is_err());
    }
}
