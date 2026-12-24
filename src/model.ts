export interface QuantityRange {
  min: number;
  max: number;
}

export type SelectionConfig =
  | { mechanic: "weighted_single" }
  | { mechanic: "independent_rolls" }
  | { mechanic: "multiple_weighted"; draws: QuantityRange; replacement: boolean };

export interface Outcome {
  id: string;
  item_id: string;
  weight: number;
  probability?: number;
  quantity: QuantityRange;
  enabled: boolean;
}

export interface Item {
  id: string;
  name: string;
  category_id?: string;
}

export interface Category {
  id: string;
  name: string;
}

export interface Variable {
  id: string;
  name: string;
  value: { kind: "numeric"; value: number } | { kind: "tag"; value: string };
}

export interface RewardSource {
  id: string;
  name: string;
  table_id: string;
}

export interface RewardTable {
  id: string;
  name: string;
  selection: SelectionConfig;
  outcomes: Outcome[];
}

export interface Project {
  id: string;
  name: string;
  items: Item[];
  categories: Category[];
  variables: Variable[];
  reward_sources: RewardSource[];
  reward_tables: RewardTable[];
}

export interface ApiEnvelope<T> {
  schema_version: number;
  data: T;
}

export interface OutcomeStats {
  outcome_id: string;
  item_id: string;
  attempts_with_grant: number;
  total_quantity: number;
  observed_probability: number;
  observed_expected_quantity: number;
}

export interface ItemStats {
  item_id: string;
  attempts_with_grant: number;
  total_quantity: number;
  observed_probability: number;
  observed_expected_quantity: number;
}

export interface SimulationResult {
  seed: number;
  iterations: number;
  total_grants: number;
  outcomes: OutcomeStats[];
  items: ItemStats[];
}

export interface ExactOutcomeSummary {
  outcome_id: string;
  probability: number | null;
  expected_quantity: number | null;
}

export interface ExactItemSummary {
  item_id: string;
  probability: number | null;
  expected_quantity: number | null;
}

export interface ExactSummary {
  outcomes: ExactOutcomeSummary[];
  items: ExactItemSummary[];
}

export type AssertionTarget = { kind: "outcome"; id: string } | { kind: "item"; id: string };

export type Assertion =
  | { kind: "probability_range"; target: AssertionTarget; min: number; max: number }
  | { kind: "expected_quantity_range"; target: AssertionTarget; min: number; max: number }
  | {
      kind: "probability_within_attempts";
      target: AssertionTarget;
      attempts: number;
      min: number;
      max: number;
    }
  | { kind: "max_probability"; target: AssertionTarget; max: number };

export type AssertionStatus = "pass" | "fail" | "unsupported";

export interface AssertionResult {
  status: AssertionStatus;
  actual: number | null;
  expected: string;
  expected_min: number | null;
  expected_max: number | null;
  message: string;
}

export interface OutcomeComparison {
  outcome_id: string;
  in_baseline: boolean;
  in_candidate: boolean;
  baseline_probability: number | null;
  candidate_probability: number | null;
  probability_delta: number | null;
  baseline_expected_quantity: number | null;
  candidate_expected_quantity: number | null;
  expected_quantity_delta: number | null;
  changed: boolean;
  unsupported: boolean;
  comparable: boolean;
}

export interface ItemComparison {
  item_id: string;
  in_baseline: boolean;
  in_candidate: boolean;
  baseline_probability: number | null;
  candidate_probability: number | null;
  probability_delta: number | null;
  baseline_expected_quantity: number | null;
  candidate_expected_quantity: number | null;
  expected_quantity_delta: number | null;
  changed: boolean;
  unsupported: boolean;
  comparable: boolean;
}

export interface ComparisonResult {
  outcomes: OutcomeComparison[];
  items: ItemComparison[];
}

export interface AssertionComparison {
  assertion: Assertion;
  baseline: AssertionResult;
  candidate: AssertionResult;
  regressed: boolean;
  improved: boolean;
  became_unsupported: boolean;
  became_supported: boolean;
}

export interface CompareResponse {
  comparison: ComparisonResult;
  assertions: AssertionComparison[];
}

export interface SavedProjectSummary {
  id: string;
  name: string;
  updated_at: number;
}

export const PRESET_FILES = [
  "classic-boss-weighted.json",
  "independent-farming.json",
  "chest-multiple-replacement.json",
  "arena-no-replacement.json",
];

export function nextId(prefix: string, existing: string[]): string {
  let n = existing.length + 1;
  while (existing.includes(`${prefix}-${n}`)) {
    n += 1;
  }
  return `${prefix}-${n}`;
}

export function emptyProject(): Project {
  return {
    id: "project-1",
    name: "Untitled project",
    items: [],
    categories: [],
    variables: [],
    reward_sources: [],
    reward_tables: [],
  };
}
