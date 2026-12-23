use crate::contract::ApiEnvelope;
use crate::error::ApiError;
use lootloop_core::model::Project;
use lootloop_core::{SimulationRequest, SimulationResult, simulate_project};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulationApiRequest {
    pub source_id: String,
    pub seed: u64,
    pub iterations: u32,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ApiErrorCode;

    fn sample_project() -> Project {
        serde_json::from_str(
            r#"{"id":"demo","name":"Demo","items":[{"id":"item-a","name":"A"},{"id":"item-b","name":"B"}],"categories":[],"variables":[],"reward_sources":[{"id":"src","name":"Source","table_id":"t"}],"reward_tables":[{"id":"t","name":"Table","selection":{"mechanic":"weighted_single"},"outcomes":[{"id":"a","item_id":"item-a","weight":1.0,"quantity":{"min":1,"max":1}},{"id":"b","item_id":"item-b","weight":3.0,"quantity":{"min":1,"max":1}}]}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn run_simulation_returns_versioned_envelope() {
        let project = sample_project();
        let request = SimulationApiRequest {
            source_id: "src".to_string(),
            seed: 99,
            iterations: 4000,
        };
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
        let request = SimulationApiRequest {
            source_id: "missing".to_string(),
            seed: 1,
            iterations: 10,
        };
        let err = run_simulation(&project, &request).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
        assert!(err.message.contains("missing"));
    }

    #[test]
    fn invalid_project_is_rejected_before_simulation() {
        let mut project = sample_project();
        project.reward_tables[0].outcomes[0].item_id = "dangling".to_string();
        let request = SimulationApiRequest {
            source_id: "src".to_string(),
            seed: 1,
            iterations: 10,
        };
        let err = run_simulation(&project, &request).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }

    #[test]
    fn zero_iterations_are_rejected() {
        let project = sample_project();
        let request = SimulationApiRequest {
            source_id: "src".to_string(),
            seed: 1,
            iterations: 0,
        };
        let err = run_simulation(&project, &request).unwrap_err();
        assert_eq!(err.code, ApiErrorCode::Validation);
    }
}
