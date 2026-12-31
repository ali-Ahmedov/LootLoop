mod store;

use lootloop_api::{
    ApiEnvelope, ApiError, Assertion, AssertionResult, CompareApiRequest, CompareApiResponse,
    ExactSummary, SimulationApiRequest, SimulationResult, agent, compare_configurations,
    evaluate_assertions, exact_summary, migrate_v1_project_with_report, parse_project_v2,
    project_from_value, run_simulation, scenario_report_cancellable,
    scenario_report_multi_cancellable, validate_project_v2,
};
use lootloop_core::CoreError;
use lootloop_core::model::Project;
use store::{ProjectSummary, Store, StoreError};
use tauri::Manager;

fn store_error(error: StoreError) -> ApiError {
    match error {
        StoreError::Db(message) => ApiError::internal(message),
        StoreError::Validation(message) => ApiError::validation(message),
    }
}

fn core_error_to_api(error: CoreError) -> ApiError {
    ApiError::from(error)
}

fn cancel_flag() -> &'static std::sync::atomic::AtomicBool {
    static FLAG: std::sync::OnceLock<std::sync::atomic::AtomicBool> = std::sync::OnceLock::new();
    FLAG.get_or_init(|| std::sync::atomic::AtomicBool::new(false))
}

fn db_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, ApiError> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| ApiError::internal(format!("cannot resolve app data directory: {e}")))?;
    Ok(dir.join("lootloop.db"))
}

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

#[tauri::command]
async fn save_project_command(
    app: tauri::AppHandle,
    project: serde_json::Value,
) -> Result<(), ApiError> {
    let project = project_from_value(project)?;
    let path = db_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let store = Store::open(&path).map_err(store_error)?;
        store.save(&project).map_err(store_error)
    })
    .await
    .map_err(|e| ApiError::internal(format!("save task failed: {e}")))?
}

#[tauri::command]
async fn list_projects_command(app: tauri::AppHandle) -> Result<Vec<ProjectSummary>, ApiError> {
    let path = db_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let store = Store::open(&path).map_err(store_error)?;
        store.list().map_err(store_error)
    })
    .await
    .map_err(|e| ApiError::internal(format!("list task failed: {e}")))?
}

#[tauri::command]
async fn load_project_command(
    app: tauri::AppHandle,
    id: String,
) -> Result<Option<Project>, ApiError> {
    let path = db_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let store = Store::open(&path).map_err(store_error)?;
        store.load(&id).map_err(store_error)
    })
    .await
    .map_err(|e| ApiError::internal(format!("load task failed: {e}")))?
}

#[tauri::command]
async fn delete_project_command(app: tauri::AppHandle, id: String) -> Result<bool, ApiError> {
    let path = db_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let store = Store::open(&path).map_err(store_error)?;
        store.delete(&id).map_err(store_error)
    })
    .await
    .map_err(|e| ApiError::internal(format!("delete task failed: {e}")))?
}

#[tauri::command]
async fn validate_v2_project_command(
    project_json: String,
) -> Result<ApiEnvelope<serde_json::Value>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let project = parse_project_v2(&project_json).map_err(core_error_to_api)?;
        let value = validate_project_v2(&project).map_err(core_error_to_api)?;
        Ok(ApiEnvelope::new(value))
    })
    .await
    .map_err(|e| ApiError::internal(format!("validate task failed: {e}")))?
}

#[tauri::command]
async fn run_v2_scenario_command(
    project_json: String,
    scenario_id: Option<String>,
    seed: u64,
    runs: u64,
) -> Result<ApiEnvelope<serde_json::Value>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        if runs == 0 || runs > 100_000 {
            return Err(ApiError::validation(
                "runs must be between 1 and 100000".to_string(),
            ));
        }
        let project = parse_project_v2(&project_json).map_err(core_error_to_api)?;
        let scenario = match &scenario_id {
            Some(id) => project
                .scenarios
                .iter()
                .find(|s| &s.id == id)
                .ok_or_else(|| ApiError::validation(format!("unknown scenario {id}")))?,
            None => project
                .scenarios
                .first()
                .ok_or_else(|| ApiError::validation("project has no scenarios"))?,
        };
        cancel_flag().store(false, std::sync::atomic::Ordering::Relaxed);
        let report = if runs > 1 {
            scenario_report_multi_cancellable(&project, scenario, seed, runs, cancel_flag())
        } else {
            scenario_report_cancellable(&project, scenario, seed, cancel_flag())
        }
        .map_err(core_error_to_api)?;
        Ok(ApiEnvelope::new(report))
    })
    .await
    .map_err(|e| ApiError::internal(format!("v2 scenario task failed: {e}")))?
}

#[tauri::command]
async fn cancel_v2_run_command() -> Result<ApiEnvelope<bool>, ApiError> {
    cancel_flag().store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(ApiEnvelope::new(true))
}

#[tauri::command]
async fn migrate_v1_command(
    project: serde_json::Value,
) -> Result<ApiEnvelope<serde_json::Value>, ApiError> {
    let project = project_from_value(project)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (migrated, warnings) = migrate_v1_project_with_report(&project);
        let project_value = serde_json::to_value(&migrated)
            .map_err(|e| ApiError::internal(format!("serialize migrated project: {e}")))?;
        let value = serde_json::json!({
            "schema_version": 2,
            "project": project_value,
            "warnings": warnings,
        });
        Ok(ApiEnvelope::new(value))
    })
    .await
    .map_err(|e| ApiError::internal(format!("migrate task failed: {e}")))?
}

#[tauri::command]
async fn agent_catalog_command() -> Result<ApiEnvelope<serde_json::Value>, ApiError> {
    Ok(ApiEnvelope::new(agent::operation_catalog()))
}

#[tauri::command]
async fn agent_execute_command(
    project_json: String,
    operation: serde_json::Value,
) -> Result<ApiEnvelope<serde_json::Value>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let project = parse_project_v2(&project_json).map_err(core_error_to_api)?;
        let value = agent::execute_operation(&project, &operation).map_err(core_error_to_api)?;
        Ok(ApiEnvelope::new(value))
    })
    .await
    .map_err(|e| ApiError::internal(format!("agent execute task failed: {e}")))?
}

#[tauri::command]
async fn agent_propose_command(
    project_json: String,
    change: serde_json::Value,
    reason: String,
    expected_version: Option<String>,
) -> Result<ApiEnvelope<serde_json::Value>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let project = parse_project_v2(&project_json).map_err(core_error_to_api)?;
        let kind: agent::ChangeKind = serde_json::from_value(change)
            .map_err(|e| ApiError::validation(format!("invalid change: {e}")))?;
        let mut session = agent::AgentSession::new(project);
        let record = session
            .propose(kind, &reason, expected_version.as_deref())
            .map_err(core_error_to_api)?;
        Ok(ApiEnvelope::new(serde_json::json!({
            "record": record,
            "version": session.version(),
        })))
    })
    .await
    .map_err(|e| ApiError::internal(format!("agent propose task failed: {e}")))?
}

#[tauri::command]
async fn agent_apply_command(
    project_json: String,
    change: serde_json::Value,
    approved: bool,
    expected_version: Option<String>,
) -> Result<ApiEnvelope<serde_json::Value>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        if !approved {
            return Err(ApiError::validation(
                "apply requires explicit approval (approved=true)".to_string(),
            ));
        }
        let project = parse_project_v2(&project_json).map_err(core_error_to_api)?;
        let kind: agent::ChangeKind = serde_json::from_value(change)
            .map_err(|e| ApiError::validation(format!("invalid change: {e}")))?;
        let mut session = agent::AgentSession::new(project);
        let record = session
            .propose(kind, "desktop apply", expected_version.as_deref())
            .map_err(core_error_to_api)?;
        if record.validation["valid"] != serde_json::json!(true) {
            return Err(ApiError::validation(format!(
                "change is invalid: {}",
                record.validation
            )));
        }
        let applied = session
            .apply(&record.id, expected_version.as_deref())
            .map_err(core_error_to_api)?;
        Ok(ApiEnvelope::new(serde_json::json!({
            "record": applied,
            "version": session.version(),
            "project_json": session.to_json().map_err(core_error_to_api)?,
        })))
    })
    .await
    .map_err(|e| ApiError::internal(format!("agent apply task failed: {e}")))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            run_simulation_command,
            exact_summary_command,
            evaluate_assertions_command,
            compare_command,
            save_project_command,
            list_projects_command,
            load_project_command,
            delete_project_command,
            validate_v2_project_command,
            run_v2_scenario_command,
            migrate_v1_command,
            cancel_v2_run_command,
            agent_catalog_command,
            agent_execute_command,
            agent_propose_command,
            agent_apply_command
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
