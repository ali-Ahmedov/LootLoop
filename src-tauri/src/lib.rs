use lootloop_api::{
    ApiEnvelope, ApiError, Assertion, AssertionResult, CompareApiRequest, CompareApiResponse,
    ExactSummary, SimulationApiRequest, SimulationResult, compare_configurations,
    evaluate_assertions, exact_summary, project_from_value, run_simulation,
};

#[tauri::command]
async fn run_simulation_command(
    project: serde_json::Value,
    request: SimulationApiRequest,
) -> Result<ApiEnvelope<SimulationResult>, ApiError> {
    let project = project_from_value(project)?;
    tauri::async_runtime::spawn_blocking(move || run_simulation(&project, &request))
        .await
        .map_err(|e| ApiError::internal(format!("simulation task failed: {e}")))?
}

#[tauri::command]
async fn exact_summary_command(
    project: serde_json::Value,
    source_id: String,
) -> Result<ApiEnvelope<ExactSummary>, ApiError> {
    let project = project_from_value(project)?;
    tauri::async_runtime::spawn_blocking(move || exact_summary(&project, &source_id))
        .await
        .map_err(|e| ApiError::internal(format!("exact summary task failed: {e}")))?
}

#[tauri::command]
async fn evaluate_assertions_command(
    project: serde_json::Value,
    source_id: String,
    assertions: Vec<Assertion>,
) -> Result<ApiEnvelope<Vec<AssertionResult>>, ApiError> {
    let project = project_from_value(project)?;
    tauri::async_runtime::spawn_blocking(move || {
        evaluate_assertions(&project, &source_id, &assertions)
    })
    .await
    .map_err(|e| ApiError::internal(format!("assertion task failed: {e}")))?
}

#[tauri::command]
async fn compare_command(
    baseline_project: serde_json::Value,
    candidate_project: serde_json::Value,
    request: CompareApiRequest,
) -> Result<ApiEnvelope<CompareApiResponse>, ApiError> {
    let baseline_project = project_from_value(baseline_project)?;
    let candidate_project = project_from_value(candidate_project)?;
    tauri::async_runtime::spawn_blocking(move || {
        compare_configurations(&baseline_project, &candidate_project, &request)
    })
    .await
    .map_err(|e| ApiError::internal(format!("comparison task failed: {e}")))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            run_simulation_command,
            exact_summary_command,
            evaluate_assertions_command,
            compare_command
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
