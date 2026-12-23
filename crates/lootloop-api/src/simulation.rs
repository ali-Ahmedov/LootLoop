use crate::contract::ApiEnvelope;
use crate::error::ApiError;
pub use lootloop_core::SimulationResult;

use lootloop_core::model::Project;
use lootloop_core::{
    CoreError, SimulationRequest, ensure_valid, expected_item_quantity, expected_outcome_quantity,
    item_probability, outcome_probability, simulate_project,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationApiRequest {
    pub source_id: String,
    pub seed: u64,
    pub iterations: u32,
}

pub fn project_from_value(value: serde_json::Value) -> Result<Project, ApiError> {
    serde_json::from_value(value)
        .map_err(|e| ApiError::validation(format!("invalid project payload: {e}")))
}

pub fn run_simulation(
    project: &Project,
    request: &SimulationApiRequest,
) -> Result<ApiEnvelope<SimulationResult>, ApiError> {
    let core_request = SimulationRequest {
        seed: request.seed,
        iterations: request.iterations,
    };
    let result =
        simulate_project(project, &request.source_id, &core_request).map_err(ApiError::from)?;
    Ok(ApiEnvelope::new(result))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExactOutcomeSummary {
    pub outcome_id: String,
    pub probability: Option<f64>,
    pub expected_quantity: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExactItemSummary {
    pub item_id: String,
    pub probability: Option<f64>,
    pub expected_quantity: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExactSummary {
    pub outcomes: Vec<ExactOutcomeSummary>,
    pub items: Vec<ExactItemSummary>,
}

fn exact_value_or_none(result: Result<f64, CoreError>) -> Result<Option<f64>, ApiError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(CoreError::Unsupported(_)) => Ok(None),
        Err(error) => Err(ApiError::from(error)),
    }
}

pub fn exact_summary(
    project: &Project,
    source_id: &str,
) -> Result<ApiEnvelope<ExactSummary>, ApiError> {
    ensure_valid(project).map_err(ApiError::from)?;
    let source = project
        .reward_sources
        .iter()
        .find(|s| s.id == source_id)
        .ok_or_else(|| ApiError::validation(format!("unknown reward source id: {source_id}")))?;
    let table = project
        .reward_tables
        .iter()
        .find(|t| t.id == source.table_id)
        .ok_or_else(|| {
            ApiError::validation(format!("unknown reward table id: {}", source.table_id))
        })?;
    let mut outcomes = Vec::new();
    for outcome in &table.outcomes {
        outcomes.push(ExactOutcomeSummary {
            outcome_id: outcome.id.clone(),
            probability: exact_value_or_none(outcome_probability(table, &outcome.id))?,
            expected_quantity: exact_value_or_none(expected_outcome_quantity(table, &outcome.id))?,
        });
    }
    let mut item_ids: Vec<String> = Vec::new();
    for outcome in &table.outcomes {
        if !item_ids.contains(&outcome.item_id) {
            item_ids.push(outcome.item_id.clone());
        }
    }
    let mut items = Vec::new();
    for item_id in item_ids {
        items.push(ExactItemSummary {
            probability: exact_value_or_none(item_probability(table, &item_id))?,
            expected_quantity: exact_value_or_none(expected_item_quantity(table, &item_id))?,
            item_id,
        });
    }
    Ok(ApiEnvelope::new(ExactSummary { outcomes, items }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ApiErrorCode;

    fn req(source_id: &str, seed: u64, iterations: u32) -> SimulationApiRequest {
        SimulationApiRequest {
            source_id: source_id.to_string(),
            seed,
            iterations,
        }
    }

    fn sample_project() -> Project {
        serde_json::from_str(
            r#"{"id":"demo","name":"Demo","items":[{"id":"item-a","name":"A"},{"id":"item-b","name":"B"}],"categories":[],"variables":[],"reward_sources":[{"id":"src","name":"Source","table_id":"t"}],"reward_tables":[{"id":"t","name":"Table","selection":{"mechanic":"weighted_single"},"outcomes":[{"id":"a","item_id":"item-a","weight":1.0,"quantity":{"min":1,"max":1}},{"id":"b","item_id":"item-b","weight":3.0,"quantity":{"min":1,"max":1}}]}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn run_simulation_returns_versioned_envelope() {
        let project = sample_project();
        let request = req("src", 99, 4000);
        let envelope = run_simulation(&project, &request).unwrap();
        assert_eq!(envelope.schema_version, crate::CURRENT_SCHEMA_VERSION);
        assert_eq!(envelope.data.seed, 99);
        assert_eq!(envelope.data.iterations, 4000);
        assert_eq!(envelope.data.total_grants, 4000);
        let json = serde_json::to_string(&envelope).unwrap();
        let back = ApiEnvelope::<SimulationResult>::from_json_str(&json).unwrap();
        assert_eq!(back, envelope);
    }

    #[test]
    fn unknown_source_is_structured_validation_error() {
        let project = sample_project();
        let request = req("missing", 1, 10);
        let err = run_simulation(&project, &request).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }

    #[test]
    fn invalid_project_is_rejected_before_simulation() {
        let mut project = sample_project();
        project.reward_tables[0].outcomes[0].item_id = "dangling".to_string();
        let request = req("src", 1, 10);
        let err = run_simulation(&project, &request).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }

    #[test]
    fn exact_summary_reports_analytical_values() {
        let project = sample_project();
        let envelope = exact_summary(&project, "src").unwrap();
        assert_eq!(envelope.schema_version, crate::CURRENT_SCHEMA_VERSION);
        let a = envelope
            .data
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "a")
            .unwrap();
        assert_eq!(a.probability, Some(0.25));
        assert_eq!(a.expected_quantity, Some(0.25));
        let item_a = envelope
            .data
            .items
            .iter()
            .find(|i| i.item_id == "item-a")
            .unwrap();
        assert_eq!(item_a.probability, Some(0.25));
    }

    #[test]
    fn exact_summary_unknown_source_is_validation_error() {
        let project = sample_project();
        let err = exact_summary(&project, "missing").unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }

    #[test]
    fn exact_summary_round_trips_through_json() {
        let project = sample_project();
        let envelope = exact_summary(&project, "src").unwrap();
        let json = serde_json::to_string(&envelope).unwrap();
        assert!(json.contains("\"schema_version\":1"));
        let back = ApiEnvelope::<ExactSummary>::from_json_str(&json).unwrap();
        assert_eq!(back, envelope);
    }

    #[test]
    fn project_from_value_rejects_garbage() {
        let err = project_from_value(serde_json::json!({"id": 1})).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }

    #[test]
    fn zero_iterations_are_rejected() {
        let project = sample_project();
        let request = req("src", 1, 0);
        let err = run_simulation(&project, &request).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }
}
