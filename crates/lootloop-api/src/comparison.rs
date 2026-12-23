use crate::contract::ApiEnvelope;
use crate::error::ApiError;
use lootloop_core::model::{Project, RewardTable};
use lootloop_core::{
    Assertion, AssertionComparison, AssertionResult, ComparisonResult, compare_assertions,
    compare_tables, ensure_valid, evaluate,
};
use serde::{Deserialize, Serialize};

pub(crate) fn resolve_table<'a>(
    project: &'a Project,
    source_id: &str,
) -> Result<&'a RewardTable, ApiError> {
    let source = project
        .reward_sources
        .iter()
        .find(|s| s.id == source_id)
        .ok_or_else(|| ApiError::validation(format!("unknown reward source id: {source_id}")))?;
    project
        .reward_tables
        .iter()
        .find(|t| t.id == source.table_id)
        .ok_or_else(|| {
            ApiError::validation(format!("unknown reward table id: {}", source.table_id))
        })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareApiRequest {
    pub baseline_source_id: String,
    pub candidate_source_id: String,
    pub assertions: Vec<Assertion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareApiResponse {
    pub comparison: ComparisonResult,
    pub assertions: Vec<AssertionComparison>,
}

pub fn evaluate_assertions(
    project: &Project,
    source_id: &str,
    assertions: &[Assertion],
) -> Result<ApiEnvelope<Vec<AssertionResult>>, ApiError> {
    ensure_valid(project).map_err(ApiError::from)?;
    let table = resolve_table(project, source_id)?;
    let mut results = Vec::new();
    for assertion in assertions {
        results.push(evaluate(table, assertion).map_err(ApiError::from)?);
    }
    Ok(ApiEnvelope::new(results))
}

pub fn compare_configurations(
    baseline_project: &Project,
    candidate_project: &Project,
    request: &CompareApiRequest,
) -> Result<ApiEnvelope<CompareApiResponse>, ApiError> {
    ensure_valid(baseline_project).map_err(ApiError::from)?;
    ensure_valid(candidate_project).map_err(ApiError::from)?;
    let baseline_table = resolve_table(baseline_project, &request.baseline_source_id)?;
    let candidate_table = resolve_table(candidate_project, &request.candidate_source_id)?;
    let comparison = compare_tables(baseline_table, candidate_table).map_err(ApiError::from)?;
    let assertions = compare_assertions(baseline_table, candidate_table, &request.assertions)
        .map_err(ApiError::from)?;
    Ok(ApiEnvelope::new(CompareApiResponse {
        comparison,
        assertions,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ApiErrorCode;
    use lootloop_core::{AssertionStatus, AssertionTarget};

    fn project(weight: f64) -> Project {
        serde_json::from_value(serde_json::json!({
            "id": "demo",
            "name": "Demo",
            "items": [{"id": "item-a", "name": "A"}, {"id": "item-b", "name": "B"}],
            "categories": [],
            "variables": [],
            "reward_sources": [{"id": "src", "name": "Source", "table_id": "t"}],
            "reward_tables": [{
                "id": "t",
                "name": "Table",
                "selection": {"mechanic": "weighted_single"},
                "outcomes": [
                    {"id": "a", "item_id": "item-a", "weight": weight, "quantity": {"min": 1, "max": 1}, "enabled": true},
                    {"id": "b", "item_id": "item-b", "weight": 3.0, "quantity": {"min": 1, "max": 1}, "enabled": true}
                ]
            }]
        }))
        .unwrap()
    }

    fn range_assertion() -> Assertion {
        Assertion::ProbabilityRange {
            target: AssertionTarget::outcome("a"),
            min: 0.2,
            max: 0.3,
        }
    }

    #[test]
    fn evaluate_assertions_reports_pass() {
        let p = project(1.0);
        let out = evaluate_assertions(&p, "src", &[range_assertion()]).unwrap();
        assert_eq!(out.data[0].status, AssertionStatus::Pass);
        assert_eq!(out.data[0].actual, Some(0.25));
    }

    #[test]
    fn compare_detects_delta_and_regression() {
        let baseline = project(1.0);
        let candidate = project(3.0);
        let request = CompareApiRequest {
            baseline_source_id: "src".to_string(),
            candidate_source_id: "src".to_string(),
            assertions: vec![range_assertion()],
        };
        let out = compare_configurations(&baseline, &candidate, &request).unwrap();
        let a = out
            .data
            .comparison
            .outcomes
            .iter()
            .find(|o| o.outcome_id == "a")
            .unwrap();
        assert!(a.changed);
        assert_eq!(a.probability_delta, Some(0.25));
        assert!(out.data.assertions[0].regressed);
    }

    #[test]
    fn unknown_source_is_validation_error() {
        let p = project(1.0);
        let err = evaluate_assertions(&p, "missing", &[range_assertion()]).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }
}
