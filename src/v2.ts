import { invoke } from "@tauri-apps/api/core";

export const V2_PRESET_FILES = [
  "rpg-grind.json",
  "gacha-pity.json",
  "looter-shooter.json",
];

export interface ApiEnvelope<T> {
  schema_version: number;
  data: T;
}

export interface V2Samples {
  count: number;
  mean: number | null;
  p50: number | null;
  p90: number | null;
}

export interface V2Exact {
  exact_success_probability?: number;
  exact_expected_roll_value?: number;
  unsupported?: string;
  expected_roll_value_unsupported?: string;
}

export interface V2ScenarioReport {
  project: string;
  scenario: string;
  source: string;
  seed: number;
  exact: V2Exact;
  attempts_done: number;
  stopped_by: string | null;
  grants_total: Record<string, number>;
  final_state: Record<string, number | string | boolean>;
  samples: V2Samples | null;
}

export async function validateV2Project(projectJson: string): Promise<unknown> {
  const envelope = await invoke<ApiEnvelope<unknown>>(
    "validate_v2_project_command",
    { projectJson },
  );
  return envelope.data;
}

export async function migrateV1Project(
  project: unknown,
): Promise<Record<string, unknown>> {
  const envelope = await invoke<ApiEnvelope<Record<string, unknown>>>(
    "migrate_v1_command",
    { project },
  );
  return envelope.data;
}

export async function runV2Scenario(
  projectJson: string,
  scenarioId: string | null,
  seed: number,
): Promise<V2ScenarioReport> {
  const envelope = await invoke<ApiEnvelope<V2ScenarioReport>>(
    "run_v2_scenario_command",
    { projectJson, scenarioId, seed },
  );
  return envelope.data;
}
