import { invoke } from "@tauri-apps/api/core";

export const V2_PRESET_FILES = ["rpg-grind.json", "gacha-pity.json", "looter-shooter.json"];

export const V2_PRESET_DESCRIPTIONS: Record<string, string> = {
  "rpg-grind.json":
    "Battle wild monsters for XP and gold (curve-based levels), then spend gold in the shop.",
  "gacha-pity.json": "Pull for the featured weapon; pity raises the odds until a hard guarantee.",
  "looter-shooter.json": "Enemy drops, ambush finds, and d20 headshot checks with armor piercing.",
};

export interface ApiEnvelope<T> {
  schema_version: number;
  data: T;
}

function unwrapEnvelope<T>(raw: unknown): T {
  if (raw === null || typeof raw !== "object") {
    throw new Error("invalid envelope: not an object");
  }
  const envelope = raw as { schema_version?: unknown; data?: unknown };
  if (envelope.schema_version !== 1) {
    throw new Error(`unsupported envelope schema_version: ${String(envelope.schema_version)}`);
  }
  if (!("data" in envelope)) {
    throw new Error("invalid envelope: missing data");
  }
  return envelope.data as T;
}

export interface V2Samples {
  count: number;
  mean: number | null;
  stddev: number | null;
  stderr_mean: number | null;
  p50: number | null;
  p90: number | null;
  series: number[] | null;
}

export interface V2Exact {
  exact_success_probability?: number;
  exact_expected_roll_value?: number;
  exact_expected_attempts?: number;
  unsupported?: string;
  expected_roll_value_unsupported?: string;
  expected_attempts_unsupported?: string;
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
  inventory?: Record<string, number>;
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

export interface HistogramBin {
  lo: number;
  hi: number;
  count: number;
}

export function histogramBins(series: readonly number[], binCount = 10): HistogramBin[] {
  const values = series.filter((value) => Number.isFinite(value));
  if (values.length === 0) {
    return [];
  }
  const bins = Math.max(1, Math.floor(binCount));
  const min = Math.min(...values);
  const max = Math.max(...values);
  if (min === max) {
    return [{ lo: min, hi: max, count: values.length }];
  }
  const width = (max - min) / bins;
  const result: HistogramBin[] = Array.from({ length: bins }, (_, i) => ({
    lo: min + i * width,
    hi: min + (i + 1) * width,
    count: 0,
  }));
  for (const value of values) {
    const index = Math.min(bins - 1, Math.floor((value - min) / width));
    result[index].count += 1;
  }
  return result;
}

export interface V2InspectorSummary {
  entityDefs: string[];
  entityCount: number;
  subsystems: string[];
}

export function inspectV2Project(json: string): V2InspectorSummary | null {
  try {
    const parsed = JSON.parse(json) as {
      project?: {
        entity_defs?: Array<{ id?: unknown }>;
        entity_instances?: unknown[];
        subsystems?: Array<{ id?: unknown }>;
      };
    };
    const project = parsed.project;
    if (!project) return null;
    return {
      entityDefs: (project.entity_defs ?? []).flatMap((def) =>
        typeof def.id === "string" ? [def.id] : [],
      ),
      entityCount: project.entity_instances?.length ?? 0,
      subsystems: (project.subsystems ?? []).flatMap((sub) =>
        typeof sub.id === "string" ? [sub.id] : [],
      ),
    };
  } catch {
    return null;
  }
}

export async function cancelV2Run(): Promise<boolean> {
  const raw = await invoke<unknown>("cancel_v2_run_command");
  return unwrapEnvelope<boolean>(raw);
}

export async function agentCatalog(): Promise<unknown> {
  const raw = await invoke<unknown>("agent_catalog_command");
  return unwrapEnvelope<unknown>(raw);
}

export async function agentExecute(
  projectJson: string,
  operation: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  const raw = await invoke<unknown>("agent_execute_command", {
    projectJson,
    operation,
  });
  return unwrapEnvelope<Record<string, unknown>>(raw);
}

export async function agentPropose(
  projectJson: string,
  change: Record<string, unknown>,
  reason: string,
  expectedVersion: string | null,
): Promise<Record<string, unknown>> {
  const raw = await invoke<unknown>("agent_propose_command", {
    projectJson,
    change,
    reason,
    expectedVersion,
  });
  return unwrapEnvelope<Record<string, unknown>>(raw);
}

export async function agentApply(
  projectJson: string,
  change: Record<string, unknown>,
  expectedVersion: string | null,
): Promise<Record<string, unknown>> {
  const raw = await invoke<unknown>("agent_apply_command", {
    projectJson,
    change,
    approved: true,
    expectedVersion,
  });
  return unwrapEnvelope<Record<string, unknown>>(raw);
}

export async function validateV2Project(projectJson: string): Promise<unknown> {
  const raw = await invoke<unknown>("validate_v2_project_command", {
    projectJson,
  });
  return unwrapEnvelope<unknown>(raw);
}

export async function migrateV1Project(project: unknown): Promise<Record<string, unknown>> {
  const raw = await invoke<unknown>("migrate_v1_command", { project });
  return unwrapEnvelope<Record<string, unknown>>(raw);
}

export async function runV2Scenario(
  projectJson: string,
  scenarioId: string | null,
  seed: number,
  runs = 1,
): Promise<V2RunReport> {
  const raw = await invoke<unknown>("run_v2_scenario_command", {
    projectJson,
    scenarioId,
    seed,
    runs,
  });
  return unwrapEnvelope<V2RunReport>(raw);
}
