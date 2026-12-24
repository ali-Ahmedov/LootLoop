import { invoke } from "@tauri-apps/api/core";

export const V2_PRESET_FILES = [
  "rpg-grind.json",
  "gacha-pity.json",
  "looter-shooter.json",
];

export const V2_PRESET_DESCRIPTIONS: Record<string, string> = {
  "rpg-grind.json":
    "Battle wild monsters for XP and gold (curve-based levels), then spend gold in the shop.",
  "gacha-pity.json":
    "Pull for the featured weapon; pity raises the odds until a hard guarantee.",
  "looter-shooter.json":
    "Enemy drops, ambush finds, and d20 headshot checks with armor piercing.",
};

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
  exact_expected_attempts?: number;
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

export interface V2MultiReport {
  project: string;
  scenario: string;
  source: string;
  seed: number;
  runs: number;
  exact: V2Exact;
  mean_grants_total: Record<string, number>;
  results: {
    seed: number;
    attempts_done: number;
    stopped_by: string | null;
    grants_total: Record<string, number>;
  }[];
}

export type V2RunReport = V2ScenarioReport | V2MultiReport;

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
  runs = 1,
): Promise<V2RunReport> {
  const envelope = await invoke<ApiEnvelope<V2RunReport>>(
    "run_v2_scenario_command",
    { projectJson, scenarioId, seed, runs },
  );
  return envelope.data;
}
