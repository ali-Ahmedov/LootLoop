import type {
  Assertion,
  AssertionResult,
  CompareResponse,
  ExactSummary,
  Outcome,
  Project,
  QuantityRange,
  RewardTable,
  SelectionConfig,
  SimulationResult,
  Variable,
} from "./model";

export type ParseResult = { ok: true; project: Project } | { ok: false; error: string };

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function reqString(record: Record<string, unknown>, key: string, path: string): string {
  const value = record[key];
  if (typeof value !== "string") {
    throw new Error(`${path}.${key} must be a string`);
  }
  return value;
}

function optString(record: Record<string, unknown>, key: string, path: string): string | undefined {
  const value = record[key];
  if (value === undefined) return undefined;
  if (typeof value !== "string") {
    throw new Error(`${path}.${key} must be a string`);
  }
  return value;
}

function reqNumber(record: Record<string, unknown>, key: string, path: string): number {
  const value = record[key];
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`${path}.${key} must be a finite number`);
  }
  return value;
}

function reqInteger(record: Record<string, unknown>, key: string, path: string): number {
  const value = reqNumber(record, key, path);
  if (!Number.isInteger(value)) {
    throw new Error(`${path}.${key} must be an integer`);
  }
  return value;
}

function reqArray(record: Record<string, unknown>, key: string, path: string): unknown[] {
  const value = record[key];
  if (!Array.isArray(value)) {
    throw new Error(`${path}.${key} must be an array`);
  }
  return value;
}

function parseQuantityRange(value: unknown, path: string): QuantityRange {
  if (!isRecord(value)) throw new Error(`${path} must be an object`);
  const min = reqInteger(value, "min", path);
  const max = reqInteger(value, "max", path);
  if (min > 4294967295 || max > 4294967295) {
    throw new Error(`${path} bounds must fit u32`);
  }
  return { min, max };
}

function parseSelection(value: unknown, path: string): SelectionConfig {
  if (!isRecord(value)) throw new Error(`${path} must be an object`);
  const mechanic = reqString(value, "mechanic", path);
  if (mechanic === "weighted_single") return { mechanic };
  if (mechanic === "independent_rolls") return { mechanic };
  if (mechanic === "multiple_weighted") {
    return {
      mechanic,
      draws: parseQuantityRange(value.draws, `${path}.draws`),
      replacement: reqBoolean(value, "replacement", path),
    };
  }
  throw new Error(`${path}.mechanic is unsupported: ${mechanic}`);
}

function reqBoolean(record: Record<string, unknown>, key: string, path: string): boolean {
  const value = record[key];
  if (typeof value !== "boolean") {
    throw new Error(`${path}.${key} must be a boolean`);
  }
  return value;
}

function parseOutcome(value: unknown, path: string): Outcome {
  if (!isRecord(value)) throw new Error(`${path} must be an object`);
  const outcome: Outcome = {
    id: reqString(value, "id", path),
    item_id: reqString(value, "item_id", path),
    weight: reqNumber(value, "weight", path),
    quantity: parseQuantityRange(value.quantity, `${path}.quantity`),
    enabled: value.enabled === undefined ? true : reqBoolean(value, "enabled", path),
  };
  if (value.probability !== undefined) {
    outcome.probability = reqNumber(value, "probability", path);
  }
  return outcome;
}

function parseVariable(value: unknown, path: string): Variable {
  if (!isRecord(value)) throw new Error(`${path} must be an object`);
  if (!isRecord(value.value)) throw new Error(`${path}.value must be an object`);
  const kind = reqString(value.value, "kind", `${path}.value`);
  if (kind === "numeric") {
    return {
      id: reqString(value, "id", path),
      name: reqString(value, "name", path),
      value: { kind, value: reqNumber(value.value, "value", `${path}.value`) },
    };
  }
  if (kind === "tag") {
    return {
      id: reqString(value, "id", path),
      name: reqString(value, "name", path),
      value: { kind, value: reqString(value.value, "value", `${path}.value`) },
    };
  }
  throw new Error(`${path}.value.kind is unsupported: ${kind}`);
}

export function parseProjectJson(text: string): ParseResult {
  try {
    const parsed: unknown = JSON.parse(text);
    if (!isRecord(parsed)) {
      return { ok: false, error: "Project file must contain a JSON object." };
    }
    let root: Record<string, unknown> = parsed;
    if ("schema_version" in parsed) {
      if (parsed.schema_version !== 1) {
        return {
          ok: false,
          error: `unsupported project file schema version: ${String(parsed.schema_version)}`,
        };
      }
      if (!isRecord(parsed.project)) {
        return { ok: false, error: "project file envelope must contain a project object" };
      }
      root = parsed.project;
    }
    const project: Project = {
      id: reqString(root, "id", "project"),
      name: reqString(root, "name", "project"),
      items: reqArray(root, "items", "project").map((entry, i) => {
        if (!isRecord(entry)) throw new Error(`project.items[${i}] must be an object`);
        const categoryId = optString(entry, "category_id", `project.items[${i}]`);
        return {
          id: reqString(entry, "id", `project.items[${i}]`),
          name: reqString(entry, "name", `project.items[${i}]`),
          ...(categoryId === undefined ? {} : { category_id: categoryId }),
        };
      }),
      categories: reqArray(root, "categories", "project").map((entry, i) => {
        if (!isRecord(entry)) throw new Error(`project.categories[${i}] must be an object`);
        return {
          id: reqString(entry, "id", `project.categories[${i}]`),
          name: reqString(entry, "name", `project.categories[${i}]`),
        };
      }),
      variables: reqArray(root, "variables", "project").map((entry, i) =>
        parseVariable(entry, `project.variables[${i}]`),
      ),
      reward_sources: reqArray(root, "reward_sources", "project").map((entry, i) => {
        if (!isRecord(entry)) {
          throw new Error(`project.reward_sources[${i}] must be an object`);
        }
        return {
          id: reqString(entry, "id", `project.reward_sources[${i}]`),
          name: reqString(entry, "name", `project.reward_sources[${i}]`),
          table_id: reqString(entry, "table_id", `project.reward_sources[${i}]`),
        };
      }),
      reward_tables: reqArray(root, "reward_tables", "project").map((entry, i) => {
        if (!isRecord(entry)) {
          throw new Error(`project.reward_tables[${i}] must be an object`);
        }
        return {
          id: reqString(entry, "id", `project.reward_tables[${i}]`),
          name: reqString(entry, "name", `project.reward_tables[${i}]`),
          selection: parseSelection(entry.selection, `project.reward_tables[${i}].selection`),
          outcomes: reqArray(entry, "outcomes", `project.reward_tables[${i}]`).map((outcome, j) =>
            parseOutcome(outcome, `project.reward_tables[${i}].outcomes[${j}]`),
          ),
        };
      }),
    };
    return { ok: true, project };
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "Invalid project file.",
    };
  }
}

function duplicateIssues(issues: string[], label: string, ids: string[]): void {
  const seen = new Set<string>();
  ids.forEach((id, i) => {
    if (id.trim() === "") issues.push(`${label}[${i}].id must not be empty`);
    else if (seen.has(id)) issues.push(`${label}[${i}].id duplicates an earlier id`);
    seen.add(id);
  });
}

function rangeIssue(range: QuantityRange): string | null {
  if (!Number.isInteger(range.min) || !Number.isInteger(range.max)) {
    return "quantity range bounds must be integers";
  }
  if (range.min > 4294967295 || range.max > 4294967295) {
    return "quantity range bounds must fit u32";
  }
  if (range.min < 1 || range.min > range.max) {
    return `invalid quantity range ${range.min}..=${range.max}`;
  }
  return null;
}

export function importRejection(project: Project): string | null {
  const issues = projectFormIssues(project);
  if (issues.length === 0) return null;
  return `${issues.length} issue(s) must be fixed first. First: ${issues[0]}`;
}

export function projectFormIssues(project: Project): string[] {
  const issues: string[] = [];
  if (project.id.trim() === "") issues.push("id must not be empty");
  if (project.name.trim() === "") issues.push("project name must not be empty");
  duplicateIssues(
    issues,
    "items",
    project.items.map((i) => i.id),
  );
  duplicateIssues(
    issues,
    "categories",
    project.categories.map((c) => c.id),
  );
  duplicateIssues(
    issues,
    "variables",
    project.variables.map((v) => v.id),
  );
  duplicateIssues(
    issues,
    "reward_sources",
    project.reward_sources.map((s) => s.id),
  );
  duplicateIssues(
    issues,
    "reward_tables",
    project.reward_tables.map((t) => t.id),
  );

  const categoryIds = new Set(project.categories.map((c) => c.id));
  const itemIds = new Set(project.items.map((i) => i.id));
  const tableIds = new Set(project.reward_tables.map((t) => t.id));

  project.items.forEach((item, i) => {
    if (item.name.trim() === "") issues.push(`items[${i}].name must not be empty`);
    if (item.category_id !== undefined && !categoryIds.has(item.category_id)) {
      issues.push(`items[${i}].category_id references unknown category ${item.category_id}`);
    }
  });
  project.categories.forEach((category, i) => {
    if (category.name.trim() === "") issues.push(`categories[${i}].name must not be empty`);
  });
  project.variables.forEach((variable, i) => {
    if (variable.name.trim() === "") issues.push(`variables[${i}].name must not be empty`);
    if (variable.value.kind === "numeric" && !Number.isFinite(variable.value.value)) {
      issues.push(`variables[${i}].value must be finite`);
    }
  });
  project.reward_sources.forEach((source, i) => {
    if (source.name.trim() === "") issues.push(`reward_sources[${i}].name must not be empty`);
    if (!tableIds.has(source.table_id)) {
      issues.push(`reward_sources[${i}].table_id references unknown table ${source.table_id}`);
    }
  });

  project.reward_tables.forEach((table, ti) => {
    const base = `reward_tables[${ti}]`;
    if (table.name.trim() === "") issues.push(`${base}.name must not be empty`);
    if (table.outcomes.length === 0) issues.push(`${base}.outcomes must not be empty`);
    duplicateIssues(
      issues,
      `${base}.outcomes`,
      table.outcomes.map((o) => o.id),
    );
    const independent = table.selection.mechanic === "independent_rolls";
    table.outcomes.forEach((outcome, oi) => {
      const at = `${base}.outcomes[${oi}]`;
      if (!itemIds.has(outcome.item_id)) {
        issues.push(`${at}.item_id references unknown item ${outcome.item_id}`);
      }
      if (!Number.isFinite(outcome.weight) || outcome.weight < 0) {
        issues.push(`${at}.weight must be finite and at least 0`);
      }
      const quantityIssue = rangeIssue(outcome.quantity);
      if (quantityIssue !== null) issues.push(`${at}.quantity: ${quantityIssue}`);
      if (independent) {
        if (
          outcome.probability === undefined ||
          !Number.isFinite(outcome.probability) ||
          outcome.probability < 0 ||
          outcome.probability > 1
        ) {
          issues.push(`${at}.probability must be in [0, 1] for independent rolls`);
        }
      } else if (outcome.probability !== undefined) {
        issues.push(`${at}.probability is not allowed under a weighted mechanic`);
      }
    });
    if (table.selection.mechanic !== "independent_rolls") {
      const total = table.outcomes.filter((o) => o.enabled).reduce((sum, o) => sum + o.weight, 0);
      if (!Number.isFinite(total) || total <= 0) {
        issues.push(`${base}.outcomes enabled weights must sum to a positive total`);
      }
    }
    if (table.selection.mechanic === "multiple_weighted") {
      const drawsIssue = rangeIssue(table.selection.draws);
      if (drawsIssue !== null) issues.push(`${base}.selection.draws: ${drawsIssue}`);
      if (!table.selection.replacement) {
        const distinct = table.outcomes.filter((o) => o.enabled && o.weight > 0).length;
        if (table.selection.draws.max > distinct) {
          issues.push(
            `${base}.selection.draws.max exceeds distinct selectable outcomes (${distinct})`,
          );
        }
      }
    }
  });
  return issues;
}

function readAssertionResult(entry: unknown, path: string): AssertionResult {
  if (!isRecord(entry)) throw new Error(`${path} must be an object`);
  const status = entry.status;
  if (status !== "pass" && status !== "fail" && status !== "unsupported") {
    throw new Error(`${path}.status is invalid`);
  }
  return {
    status,
    actual: nullableNumber(entry.actual, `${path}.actual`),
    expected: reqString(entry, "expected", path),
    expected_min: nullableNumber(entry.expected_min, `${path}.expected_min`),
    expected_max: nullableNumber(entry.expected_max, `${path}.expected_max`),
    message: reqString(entry, "message", path),
  };
}

export function parseAssertionResultsEnvelope(value: unknown): EnvelopeResult<AssertionResult[]> {
  try {
    if (!isRecord(value)) throw new Error("response must be an object");
    if (value.schema_version !== 1) {
      throw new Error(`unsupported schema version: ${String(value.schema_version)}`);
    }
    const data = value.data;
    if (!Array.isArray(data)) throw new Error("assertion results must be an array");
    return {
      ok: true,
      data: data.map((entry, i) => readAssertionResult(entry, `results[${i}]`)),
    };
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "Invalid assertion response.",
    };
  }
}

function readComparisonEntry(entry: unknown, path: string, idKey: string): Record<string, unknown> {
  if (!isRecord(entry)) throw new Error(`${path} must be an object`);
  const readBool = (key: string) => reqBoolean(entry, key, path);
  const readNullable = (key: string) => nullableNumber(entry[key], `${path}.${key}`);
  return {
    [idKey]: reqString(entry, idKey, path),
    in_baseline: readBool("in_baseline"),
    in_candidate: readBool("in_candidate"),
    baseline_probability: readNullable("baseline_probability"),
    candidate_probability: readNullable("candidate_probability"),
    probability_delta: readNullable("probability_delta"),
    baseline_expected_quantity: readNullable("baseline_expected_quantity"),
    candidate_expected_quantity: readNullable("candidate_expected_quantity"),
    expected_quantity_delta: readNullable("expected_quantity_delta"),
    changed: readBool("changed"),
    unsupported: readBool("unsupported"),
    comparable: readBool("comparable"),
  };
}

function readAssertionShape(entry: unknown, path: string): Assertion {
  if (!isRecord(entry)) throw new Error(`${path} must be an object`);
  const kind = reqString(entry, "kind", path);
  if (
    kind !== "probability_range" &&
    kind !== "expected_quantity_range" &&
    kind !== "probability_within_attempts" &&
    kind !== "max_probability"
  ) {
    throw new Error(`${path}.kind is unsupported: ${kind}`);
  }
  if (!isRecord(entry.target)) throw new Error(`${path}.target must be an object`);
  const targetKind = reqString(entry.target, "kind", `${path}.target`);
  if (targetKind !== "outcome" && targetKind !== "item") {
    throw new Error(`${path}.target.kind is unsupported: ${targetKind}`);
  }
  reqString(entry.target, "id", `${path}.target`);
  if (kind !== "max_probability") {
    finiteNumber(entry.min, `${path}.min`);
    finiteNumber(entry.max, `${path}.max`);
  } else {
    finiteNumber(entry.max, `${path}.max`);
  }
  if (kind === "probability_within_attempts") {
    finiteNumber(entry.attempts, `${path}.attempts`);
  }
  return entry as Assertion;
}

export function parseCompareEnvelope(value: unknown): EnvelopeResult<CompareResponse> {
  try {
    const data = envelopeData(value);
    if (!isRecord(data) || !isRecord(data.comparison)) {
      throw new Error("comparison must be an object");
    }
    if (!Array.isArray(data.comparison.outcomes) || !Array.isArray(data.comparison.items)) {
      throw new Error("comparison outcomes/items must be arrays");
    }
    if (!Array.isArray(data.assertions)) {
      throw new Error("comparison assertions must be an array");
    }
    return {
      ok: true,
      data: {
        comparison: {
          outcomes: data.comparison.outcomes.map((entry, i) =>
            readComparisonEntry(entry, `outcomes[${i}]`, "outcome_id"),
          ) as unknown as CompareResponse["comparison"]["outcomes"],
          items: data.comparison.items.map((entry, i) =>
            readComparisonEntry(entry, `items[${i}]`, "item_id"),
          ) as unknown as CompareResponse["comparison"]["items"],
        },
        assertions: data.assertions.map((entry, i) => {
          if (!isRecord(entry)) throw new Error(`assertions[${i}] must be an object`);
          return {
            assertion: readAssertionShape(entry.assertion, `assertions[${i}].assertion`),
            baseline: readAssertionResult(entry.baseline, `assertions[${i}].baseline`),
            candidate: readAssertionResult(entry.candidate, `assertions[${i}].candidate`),
            regressed: reqBoolean(entry, "regressed", `assertions[${i}]`),
            improved: reqBoolean(entry, "improved", `assertions[${i}]`),
            became_unsupported: reqBoolean(entry, "became_unsupported", `assertions[${i}]`),
            became_supported: reqBoolean(entry, "became_supported", `assertions[${i}]`),
          };
        }),
      },
    };
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "Invalid comparison response.",
    };
  }
}

export type RunInputsResult =
  { ok: true; seed: number; iterations: number } | { ok: false; error: string };

export function validateRunInputs(seedText: string, iterationsText: string): RunInputsResult {
  const seed = Number(seedText);
  const iterations = Number(iterationsText);
  if (seedText.trim() === "" || !Number.isSafeInteger(seed) || seed < 0) {
    return { ok: false, error: "Seed must be a non-negative integer." };
  }
  if (
    iterationsText.trim() === "" ||
    !Number.isSafeInteger(iterations) ||
    iterations < 1 ||
    iterations > 4294967295
  ) {
    return { ok: false, error: "Iterations must be between 1 and 4294967295." };
  }
  return { ok: true, seed, iterations };
}

export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error !== null && typeof error === "object" && "message" in error) {
    const message = (error as { message: unknown }).message;
    if (typeof message === "string") return message;
  }
  return "Simulation failed.";
}

function envelopeData(value: unknown): Record<string, unknown> {
  if (!isRecord(value)) throw new Error("response must be an object");
  if (value.schema_version !== 1) {
    throw new Error(`unsupported schema version: ${String(value.schema_version)}`);
  }
  if (!isRecord(value.data)) throw new Error("response data must be an object");
  return value.data;
}

function finiteNumber(value: unknown, path: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`${path} must be a finite number`);
  }
  return value;
}

function nullableNumber(value: unknown, path: string): number | null {
  if (value === null) return null;
  return finiteNumber(value, path);
}

export type EnvelopeResult<T> = { ok: true; data: T } | { ok: false; error: string };

export interface SimulationReport {
  schema_version: 1;
  kind: "lootloop-simulation-report";
  project: { id: string; name: string };
  source_id: string;
  source_name: string;
  table: RewardTable;
  comparison: CompareResponse | null;
  simulation: SimulationResult;
  exact: ExactSummary | null;
  assertions: AssertionResult[] | null;
}

export function buildReport(args: {
  project: Project;
  sourceId: string;
  simulation: SimulationResult;
  exact: ExactSummary | null;
  assertions: AssertionResult[] | null;
  table: RewardTable;
  comparison: CompareResponse | null;
}): SimulationReport {
  const source = args.project.reward_sources.find((s) => s.id === args.sourceId);
  return {
    schema_version: 1,
    kind: "lootloop-simulation-report",
    project: { id: args.project.id, name: args.project.name },
    source_id: args.sourceId,
    source_name: source?.name ?? args.sourceId,
    simulation: args.simulation,
    exact: args.exact,
    assertions: args.assertions,
    table: args.table,
    comparison: args.comparison,
  };
}

export function parseSimulationEnvelope(value: unknown): EnvelopeResult<SimulationResult> {
  try {
    const data = envelopeData(value);
    const readStats = (entries: unknown, path: string) => {
      if (!Array.isArray(entries)) throw new Error(`${path} must be an array`);
      return entries.map((entry, i) => {
        if (!isRecord(entry)) throw new Error(`${path}[${i}] must be an object`);
        return {
          attempts_with_grant: finiteNumber(entry.attempts_with_grant, `${path}[${i}]`),
          total_quantity: finiteNumber(entry.total_quantity, `${path}[${i}]`),
          observed_probability: finiteNumber(entry.observed_probability, `${path}[${i}]`),
          observed_expected_quantity: finiteNumber(
            entry.observed_expected_quantity,
            `${path}[${i}]`,
          ),
        };
      });
    };
    const outcomes = readStats(data.outcomes, "outcomes").map((stats, i) => {
      const raw = (data.outcomes as unknown[])[i] as Record<string, unknown>;
      return {
        outcome_id: reqString(raw, "outcome_id", `outcomes[${i}]`),
        item_id: reqString(raw, "item_id", `outcomes[${i}]`),
        ...stats,
      };
    });
    const items = readStats(data.items, "items").map((stats, i) => {
      const raw = (data.items as unknown[])[i] as Record<string, unknown>;
      return { item_id: reqString(raw, "item_id", `items[${i}]`), ...stats };
    });
    return {
      ok: true,
      data: {
        seed: finiteNumber(data.seed, "seed"),
        iterations: finiteNumber(data.iterations, "iterations"),
        total_grants: finiteNumber(data.total_grants, "total_grants"),
        outcomes,
        items,
      },
    };
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "Invalid simulation response.",
    };
  }
}

export function parseExactEnvelope(value: unknown): EnvelopeResult<ExactSummary> {
  try {
    const data = envelopeData(value);
    if (!Array.isArray(data.outcomes) || !Array.isArray(data.items)) {
      throw new Error("exact summary outcomes/items must be arrays");
    }
    return {
      ok: true,
      data: {
        outcomes: data.outcomes.map((entry, i) => {
          if (!isRecord(entry)) throw new Error(`outcomes[${i}] must be an object`);
          return {
            outcome_id: reqString(entry, "outcome_id", `outcomes[${i}]`),
            probability: nullableNumber(entry.probability, `outcomes[${i}].probability`),
            expected_quantity: nullableNumber(
              entry.expected_quantity,
              `outcomes[${i}].expected_quantity`,
            ),
          };
        }),
        items: data.items.map((entry, i) => {
          if (!isRecord(entry)) throw new Error(`items[${i}] must be an object`);
          return {
            item_id: reqString(entry, "item_id", `items[${i}]`),
            probability: nullableNumber(entry.probability, `items[${i}].probability`),
            expected_quantity: nullableNumber(
              entry.expected_quantity,
              `items[${i}].expected_quantity`,
            ),
          };
        }),
      },
    };
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : "Invalid exact summary response.",
    };
  }
}
