use lootloop_api::{
    ApiEnvelope, ApiError, ExactSummary, SimulationApiRequest, SimulationResult, exact_summary,
    run_simulation,
};
use lootloop_core::model::Project;

fn parse_project(value: serde_json::Value) -> Result<Project, ApiError> {
    serde_json::from_value(value)
        .map_err(|e| ApiError::validation(format!("invalid project payload: {e}")))
}

#[tauri::command]
fn run_simulation_command(
    project: serde_json::Value,
    request: SimulationApiRequest,
) -> Result<ApiEnvelope<SimulationResult>, ApiError> {
    let project = parse_project(project)?;
    run_simulation(&project, &request)
}

#[tauri::command]
fn exact_summary_command(
    project: serde_json::Value,
    source_id: String,
) -> Result<ApiEnvelope<ExactSummary>, ApiError> {
    let project = parse_project(project)?;
    exact_summary(&project, &source_id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            run_simulation_command,
            exact_summary_command
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
