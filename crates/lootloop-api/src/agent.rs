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
            let runs = operation.get("runs").and_then(|v| v.as_u64()).unwrap_or(1);
            if runs > 1 {
                crate::model_v2::scenario_report_multi(project, &scenario, seed, runs)
            } else {
                scenario_report(project, &scenario, seed)
            }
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

pub fn model_version(project: &ProjectV2) -> String {
    let canonical = serde_json::to_value(project)
        .map(|value| value.to_string())
        .unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in canonical.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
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
    AddEntityInstance {
        instance: lootloop_core::EntityInstanceDef,
    },
    RemoveEntityInstance {
        id: String,
    },
    SetEntityProperty {
        entity: String,
        property: String,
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
    id: String,
    project: ProjectV2,
    changes: Vec<ChangeRecord>,
    next_change: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionSnapshot {
    id: String,
    project: ProjectV2,
    changes: Vec<ChangeRecord>,
    next_change: u64,
}

impl AgentSession {
    pub fn new(project: ProjectV2) -> Self {
        Self::with_id("default", project)
    }

    pub fn with_id(id: &str, project: ProjectV2) -> Self {
        Self {
            id: id.to_string(),
            project,
            changes: Vec::new(),
            next_change: 1,
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn version(&self) -> String {
        model_version(&self.project)
    }

    fn check_version(&self, expected: Option<&str>) -> Result<()> {
        if let Some(expected) = expected {
            let current = self.version();
            if expected != current {
                return Err(CoreError::Validation(format!(
                    "version conflict: expected model version {expected}, current is {current}"
                )));
            }
        }
        Ok(())
    }

    pub fn save_to_dir(&self, dir: &std::path::Path) -> Result<()> {
        std::fs::create_dir_all(dir).map_err(|e| {
            CoreError::Validation(format!("cannot create session dir {}: {e}", dir.display()))
        })?;
        let snapshot = SessionSnapshot {
            id: self.id.clone(),
            project: self.project.clone(),
            changes: self.changes.clone(),
            next_change: self.next_change,
        };
        let text = serde_json::to_string_pretty(&snapshot)
            .map_err(|e| CoreError::Validation(e.to_string()))?;
        std::fs::write(dir.join(format!("{}.json", self.id)), text)
            .map_err(|e| CoreError::Validation(format!("cannot write session {}: {e}", self.id)))?;
        Ok(())
    }

    pub fn load_from_dir(dir: &std::path::Path, id: &str) -> Result<Self> {
        let path = dir.join(format!("{id}.json"));
        let text = std::fs::read_to_string(&path).map_err(|e| {
            CoreError::Validation(format!(
                "cannot read session {id} at {}: {e}",
                path.display()
            ))
        })?;
        let snapshot: SessionSnapshot =
            serde_json::from_str(&text).map_err(|e| CoreError::Validation(e.to_string()))?;
        Ok(Self {
            id: snapshot.id,
            project: snapshot.project,
            changes: snapshot.changes,
            next_change: snapshot.next_change,
        })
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
            ChangeKind::AddEntityInstance { instance } => {
                let previous = serde_json::json!(null);
                let new_value = serde_json::to_value(instance).unwrap_or(JsonValue::Null);
                project.entity_instances.push(instance.clone());
                Ok((
                    format!("entity instance {}", instance.id),
                    previous,
                    new_value,
                ))
            }
            ChangeKind::RemoveEntityInstance { id } => {
                let position = project
                    .entity_instances
                    .iter()
                    .position(|i| &i.id == id)
                    .ok_or_else(|| {
                        CoreError::Validation(format!("unknown entity instance {id}"))
                    })?;
                let removed = project.entity_instances.remove(position);
                Ok((
                    format!("entity instance {id}"),
                    serde_json::to_value(&removed).unwrap_or(JsonValue::Null),
                    serde_json::json!(null),
                ))
            }
            ChangeKind::SetEntityProperty {
                entity,
                property,
                value,
            } => {
                let instance = project
                    .entity_instances
                    .iter_mut()
                    .find(|i| &i.id == entity)
                    .ok_or_else(|| {
                        CoreError::Validation(format!("unknown entity instance {entity}"))
                    })?;
                let previous = instance
                    .values
                    .get(property)
                    .cloned()
                    .map(|v| serde_json::to_value(v).unwrap_or(JsonValue::Null))
                    .unwrap_or(JsonValue::Null);
                instance.values.insert(property.clone(), value.clone());
                Ok((
                    format!("entity {entity} property {property}"),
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

    pub fn propose(
        &mut self,
        kind: ChangeKind,
        reason: &str,
        expected_version: Option<&str>,
    ) -> Result<ChangeRecord> {
        self.check_version(expected_version)?;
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

    pub fn apply(
        &mut self,
        change_id: &str,
        expected_version: Option<&str>,
    ) -> Result<ChangeRecord> {
        self.check_version(expected_version)?;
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

    pub fn reject(
        &mut self,
        change_id: &str,
        expected_version: Option<&str>,
    ) -> Result<ChangeRecord> {
        self.check_version(expected_version)?;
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanStep {
    Operation(JsonValue),
    Propose { change: ChangeKind, reason: String },
    ApplyLast,
    RejectLast,
}

pub trait ModelingProvider {
    fn plan(&self, request: &str, catalog: &JsonValue) -> Result<Vec<PlanStep>>;
}

#[derive(Debug, Clone)]
pub struct ScriptedProvider {
    pub steps: Vec<PlanStep>,
}

impl ModelingProvider for ScriptedProvider {
    fn plan(&self, _request: &str, _catalog: &JsonValue) -> Result<Vec<PlanStep>> {
        Ok(self.steps.clone())
    }
}

pub fn run_workflow(
    session: &mut AgentSession,
    provider: &dyn ModelingProvider,
    request: &str,
    approved: bool,
) -> Result<JsonValue> {
    let baseline_version = session.version();
    let steps = provider.plan(request, &operation_catalog())?;
    let mut step_results: Vec<JsonValue> = Vec::new();
    for step in &steps {
        match step {
            PlanStep::Operation(operation) => {
                let result = execute_operation(session.project(), operation)?;
                step_results.push(serde_json::json!({"kind": "operation", "op": operation.get("op"), "result": result}));
            }
            PlanStep::Propose { change, reason } => {
                let kind = change;
                let record = session.propose(kind.clone(), reason, None)?;
                step_results.push(serde_json::json!({"kind": "propose", "change_id": record.id, "valid": record.validation["valid"]}));
            }
            PlanStep::ApplyLast => {
                if !approved {
                    return Err(CoreError::Validation(
                        "apply requires explicit approval (approved=false)".to_string(),
                    ));
                }
                let change_id = session
                    .changes()
                    .iter()
                    .rev()
                    .find(|c| c.status == "proposed")
                    .map(|c| c.id.clone())
                    .ok_or_else(|| {
                        CoreError::Validation("no proposed change to apply".to_string())
                    })?;
                let record = session.apply(&change_id, None)?;
                step_results.push(serde_json::json!({"kind": "apply", "change_id": record.id}));
            }
            PlanStep::RejectLast => {
                let change_id = session
                    .changes()
                    .iter()
                    .rev()
                    .find(|c| c.status == "proposed")
                    .map(|c| c.id.clone())
                    .ok_or_else(|| {
                        CoreError::Validation("no proposed change to reject".to_string())
                    })?;
                let record = session.reject(&change_id, None)?;
                step_results.push(serde_json::json!({"kind": "reject", "change_id": record.id}));
            }
        }
    }
    Ok(serde_json::json!({
        "ok": true,
        "command": "workflow",
        "request": request,
        "baseline_version": baseline_version,
        "final_version": session.version(),
        "approved": approved,
        "steps": step_results,
        "changes": session.changes(),
    }))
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
                None,
            )
            .unwrap();
        assert_eq!(record.status, "proposed");
        assert_eq!(record.validation["valid"], serde_json::json!(true));
        assert_eq!(session.project().scenarios[0].inputs.len(), 0);
        let applied = session.apply(&record.id, None).unwrap();
        assert_eq!(applied.status, "applied");
        assert_eq!(
            session.project().scenarios[0].inputs["price_multiplier"],
            FormulaValue::Num(1.15)
        );
        assert!(session.apply(&record.id, None).is_err());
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
                None,
            )
            .unwrap();
        assert_eq!(record.validation["valid"], serde_json::json!(false));
        assert!(session.apply(&record.id, None).is_err());
        let rejected = session.reject(&record.id, None).unwrap();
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
                None,
            )
            .unwrap();
        assert_eq!(record.validation["valid"], serde_json::json!(true));
        session.apply(&record.id, None).unwrap();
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
    fn workflow_second_location_staffing_and_persistence() {
        let project = parse_project_v2(EXTERNAL).unwrap();
        let mut session = AgentSession::with_id("workflow-test", project);
        let mean_cash = |session: &AgentSession| {
            let report = execute_operation(
                session.project(),
                &serde_json::json!({"op": "run", "scenario": "trading-week", "seed": 42, "runs": 200}),
            )
            .unwrap();
            let rows = report["results"].as_array().unwrap();
            let total: f64 = rows
                .iter()
                .map(|row| row["final_state"]["cash"].as_f64().unwrap_or(0.0))
                .sum();
            total / rows.len() as f64
        };
        let baseline_cash = mean_cash(&session);
        let baseline_version = session.version();

        let provider = ScriptedProvider {
            steps: vec![
                PlanStep::Propose {
                    change: ChangeKind::AddEntityInstance {
                        instance: lootloop_core::EntityInstanceDef {
                            id: "batch-s2".to_string(),
                            def_id: "batch".to_string(),
                            values: [
                                ("qty".to_string(), FormulaValue::Num(25.0)),
                                (
                                    "product".to_string(),
                                    FormulaValue::Choice("widget".to_string()),
                                ),
                                ("loc".to_string(), FormulaValue::Choice("south".to_string())),
                            ]
                            .into_iter()
                            .collect(),
                        },
                    },
                    reason: "stock second location".to_string(),
                },
                PlanStep::ApplyLast,
                PlanStep::Propose {
                    change: ChangeKind::AddEntityInstance {
                        instance: lootloop_core::EntityInstanceDef {
                            id: "emp-5".to_string(),
                            def_id: "employee".to_string(),
                            values: [
                                ("productivity".to_string(), FormulaValue::Num(1.3)),
                                ("loc".to_string(), FormulaValue::Choice("south".to_string())),
                            ]
                            .into_iter()
                            .collect(),
                        },
                    },
                    reason: "increase south staffing".to_string(),
                },
                PlanStep::ApplyLast,
                PlanStep::Propose {
                    change: ChangeKind::SetScenarioInput {
                        scenario: "trading-week".to_string(),
                        variable: "price_multiplier".to_string(),
                        value: FormulaValue::Num(1.15),
                    },
                    reason: "premium pricing".to_string(),
                },
                PlanStep::ApplyLast,
            ],
        };
        let denied = run_workflow(&mut session, &provider, "second location", false);
        assert!(denied.is_err(), "apply without approval must be refused");
        let workflow = run_workflow(&mut session, &provider, "second location", true).unwrap();
        assert_eq!(
            workflow["baseline_version"],
            serde_json::json!(baseline_version)
        );
        assert_ne!(
            workflow["final_version"],
            serde_json::json!(baseline_version)
        );
        let candidate_cash = mean_cash(&session);
        assert!(
            (candidate_cash - baseline_cash).abs() > 0.01,
            "candidate {candidate_cash} vs baseline {baseline_cash} should differ"
        );

        let dir = std::env::temp_dir().join("lootloop-agent-session-test");
        let _ = std::fs::remove_dir_all(&dir);
        session.save_to_dir(&dir).unwrap();
        let restored = AgentSession::load_from_dir(&dir, "workflow-test").unwrap();
        assert_eq!(restored.version(), session.version());
        assert_eq!(restored.changes().len(), session.changes().len());
        let _ = std::fs::remove_dir_all(&dir);

        let stale = session.propose(
            ChangeKind::SetScenarioInput {
                scenario: "trading-week".to_string(),
                variable: "price_multiplier".to_string(),
                value: FormulaValue::Num(1.0),
            },
            "stale write",
            Some(&baseline_version),
        );
        assert!(stale.is_err(), "stale version must conflict");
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
