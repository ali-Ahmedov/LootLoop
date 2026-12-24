import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { PRESET_FILES, emptyProject, nextId, type Project } from "./model";
import {
  buildReport,
  errorText,
  importRejection,
  parseAssertionResultsEnvelope,
  parseCompareEnvelope,
  parseExactEnvelope,
  parseProjectJson,
  parseSimulationEnvelope,
  projectFormIssues,
  validateRunInputs,
} from "./project";

function validProject(): Project {
  const project = emptyProject();
  project.items = [{ id: "item-a", name: "A" }];
  project.reward_tables = [
    {
      id: "t",
      name: "Table",
      selection: { mechanic: "weighted_single" },
      outcomes: [
        {
          id: "o1",
          item_id: "item-a",
          weight: 1,
          quantity: { min: 1, max: 2 },
          enabled: true,
        },
      ],
    },
  ];
  project.reward_sources = [{ id: "src", name: "Source", table_id: "t" }];
  return project;
}

describe("parseProjectJson", () => {
  it("round-trips a valid project", () => {
    const project = validProject();
    const result = parseProjectJson(JSON.stringify(project));
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.project).toEqual(project);
  });

  it("rejects malformed JSON and missing required collections", () => {
    expect(parseProjectJson("not json").ok).toBe(false);
    expect(parseProjectJson('{"id":"x","name":"X"}').ok).toBe(false);
  });

  it("rejects deep shape errors with a useful message", () => {
    const project = validProject() as unknown as Record<string, unknown>;
    const tables = project.reward_tables as Array<Record<string, unknown>>;
    const outcomes = tables[0].outcomes as Array<Record<string, unknown>>;
    outcomes[0].quantity = { min: "one", max: 2 };
    const result = parseProjectJson(JSON.stringify(project));
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error).toContain("quantity");
  });

  it("rejects non-finite and fractional quantities", () => {
    const text = JSON.stringify(validProject()).replace('"min":1', '"min":1.5');
    expect(parseProjectJson(text).ok).toBe(false);
  });
});

describe("projectFormIssues", () => {
  it("accepts the valid fixture", () => {
    expect(projectFormIssues(validProject())).toEqual([]);
  });

  it("flags dangling references, bad ranges, and probability misuse", () => {
    const project = validProject();
    project.items[0].category_id = "missing-cat";
    project.reward_tables[0].outcomes[0].item_id = "missing-item";
    project.reward_tables[0].outcomes[0].probability = 0.5;
    project.reward_tables[0].outcomes[0].quantity = { min: 3, max: 1 };
    project.reward_sources[0].table_id = "missing-table";
    const issues = projectFormIssues(project);
    expect(issues.some((i) => i.includes("category_id"))).toBe(true);
    expect(issues.some((i) => i.includes("item_id"))).toBe(true);
    expect(issues.some((i) => i.includes("probability is not allowed"))).toBe(true);
    expect(issues.some((i) => i.includes("quantity"))).toBe(true);
    expect(issues.some((i) => i.includes("table_id"))).toBe(true);
  });

  it("flags duplicate ids and empty names", () => {
    const project = validProject();
    project.items.push({ id: "item-a", name: "" });
    const issues = projectFormIssues(project);
    expect(issues.some((i) => i.includes("duplicates"))).toBe(true);
    expect(issues.some((i) => i.includes("name must not be empty"))).toBe(true);
  });
});

describe("validateRunInputs", () => {
  it("accepts valid seed and iterations", () => {
    expect(validateRunInputs("42", "1000")).toEqual({ ok: true, seed: 42, iterations: 1000 });
    expect(validateRunInputs("0", "4294967295").ok).toBe(true);
  });

  it("rejects blank seed and out-of-range iterations", () => {
    expect(validateRunInputs("", "10").ok).toBe(false);
    expect(validateRunInputs("1", "").ok).toBe(false);
    expect(validateRunInputs("1", "4294967296").ok).toBe(false);
    expect(validateRunInputs("-1", "10").ok).toBe(false);
    expect(validateRunInputs("1.5", "10").ok).toBe(false);
  });
});

describe("errorText", () => {
  it("extracts ApiError messages and falls back safely", () => {
    expect(errorText({ code: "validation", message: "bad source" })).toBe("bad source");
    expect(errorText("plain failure")).toBe("plain failure");
    expect(errorText(42)).toBe("Simulation failed.");
  });
});

describe("response envelope parsing", () => {
  it("accepts a well-formed simulation envelope", () => {
    const result = parseSimulationEnvelope({
      schema_version: 1,
      data: {
        seed: 42,
        iterations: 2,
        total_grants: 2,
        outcomes: [
          {
            outcome_id: "a",
            item_id: "item-a",
            attempts_with_grant: 2,
            total_quantity: 3,
            observed_probability: 1,
            observed_expected_quantity: 1.5,
          },
        ],
        items: [],
      },
    });
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.data.outcomes[0].outcome_id).toBe("a");
  });

  it("rejects wrong version and malformed stats", () => {
    expect(parseSimulationEnvelope({ schema_version: 2, data: {} }).ok).toBe(false);
    expect(
      parseExactEnvelope({
        schema_version: 1,
        data: { outcomes: [{ outcome_id: "a", probability: "high" }], items: [] },
      }).ok,
    ).toBe(false);
    expect(
      parseExactEnvelope({
        schema_version: 1,
        data: {
          outcomes: [{ outcome_id: "a", probability: null, expected_quantity: 0.5 }],
          items: [],
        },
      }).ok,
    ).toBe(true);
  });
});

describe("assertion and compare envelope parsing", () => {
  it("round-trips assertion results including unsupported null actual", () => {
    const result = parseAssertionResultsEnvelope({
      schema_version: 1,
      data: [
        {
          status: "unsupported",
          actual: null,
          expected: "0.2..=0.3",
          expected_min: 0.2,
          expected_max: 0.3,
          message: "unsupported: exact unavailable",
        },
      ],
    });
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.data[0].status).toBe("unsupported");
      expect(result.data[0].actual).toBeNull();
    }
  });

  it("rejects malformed assertion results and compare payloads", () => {
    expect(
      parseAssertionResultsEnvelope({
        schema_version: 1,
        data: [
          {
            status: "banana",
            actual: 1,
            expected: "x",
            expected_min: 0,
            expected_max: 1,
            message: "m",
          },
        ],
      }).ok,
    ).toBe(false);
    expect(
      parseCompareEnvelope({
        schema_version: 1,
        data: { comparison: { outcomes: [], items: [{ item_id: "gem" }] }, assertions: [] },
      }).ok,
    ).toBe(false);
    expect(
      parseCompareEnvelope({
        schema_version: 2,
        data: { comparison: { outcomes: [], items: [] }, assertions: [] },
      }).ok,
    ).toBe(false);
  });

  it("accepts a well-formed compare envelope", () => {
    const result = parseCompareEnvelope({
      schema_version: 1,
      data: {
        comparison: {
          outcomes: [
            {
              outcome_id: "a",
              in_baseline: true,
              in_candidate: true,
              baseline_probability: 0.25,
              candidate_probability: 0.5,
              probability_delta: 0.25,
              baseline_expected_quantity: 0.25,
              candidate_expected_quantity: 0.5,
              expected_quantity_delta: 0.25,
              changed: true,
              unsupported: false,
              comparable: true,
            },
          ],
          items: [],
        },
        assertions: [],
      },
    });
    expect(result.ok).toBe(true);
    if (result.ok) expect(result.data.comparison.outcomes[0].outcome_id).toBe("a");
  });
});

describe("importRejection", () => {
  it("accepts a valid project and rejects a dangling reference", () => {
    expect(importRejection(validProject())).toBeNull();
    const project = validProject();
    project.reward_tables[0].outcomes[0].item_id = "missing";
    const rejection = importRejection(project);
    expect(rejection).toContain("item_id");
  });
});

describe("project file envelope", () => {
  it("accepts enveloped and legacy bare project files", () => {
    const project = validProject();
    const enveloped = parseProjectJson(JSON.stringify({ schema_version: 1, project }));
    expect(enveloped.ok).toBe(true);
    const legacy = parseProjectJson(JSON.stringify(project));
    expect(legacy.ok).toBe(true);
  });

  it("rejects unsupported file versions and oversized quantities", () => {
    expect(
      parseProjectJson(JSON.stringify({ schema_version: 2, project: validProject() })).ok,
    ).toBe(false);
    const oversized = JSON.stringify(validProject()).replace('"min":1', '"min":4294967296');
    expect(parseProjectJson(oversized).ok).toBe(false);
  });

  it("flags an empty project id as an import rejection", () => {
    const project = validProject();
    project.id = "";
    expect(importRejection(project)).toContain("id must not be empty");
  });
});

describe("buildReport", () => {
  it("assembles a self-describing report with run metadata", () => {
    const project = validProject();
    const report = buildReport({
      project,
      sourceId: "src",
      simulation: {
        seed: 42,
        iterations: 100,
        total_grants: 100,
        outcomes: [],
        items: [],
      },
      exact: { outcomes: [], items: [] },
      assertions: [
        {
          status: "pass",
          actual: 0.25,
          expected: "0.2..=0.3",
          expected_min: 0.2,
          expected_max: 0.3,
          message: "pass: actual 0.25 vs expected 0.2..=0.3",
        },
      ],
      table: project.reward_tables[0],
      comparison: null,
    });
    expect(report.schema_version).toBe(1);
    expect(report.kind).toBe("lootloop-simulation-report");
    expect(report.project).toEqual({ id: project.id, name: project.name });
    expect(report.source_id).toBe("src");
    expect(report.source_name).toBe("Source");
    expect(report.table.id).toBe("t");
    expect(report.simulation.seed).toBe(42);
    expect(report.simulation.iterations).toBe(100);
    expect(report.exact).toEqual({ outcomes: [], items: [] });
    expect(report.assertions?.[0].status).toBe("pass");
    expect(report.comparison).toBeNull();
  });

  it("falls back to the source id when the source is missing", () => {
    const project = validProject();
    const report = buildReport({
      project,
      sourceId: "missing-source",
      simulation: { seed: 1, iterations: 1, total_grants: 0, outcomes: [], items: [] },
      exact: null,
      assertions: null,
      table: project.reward_tables[0],
      comparison: null,
    });
    expect(report.source_name).toBe("missing-source");
  });
});

describe("bundled presets", () => {
  it("every preset parses and passes form validation", () => {
    const dir = join(process.cwd(), "public", "presets");
    const files = readdirSync(dir)
      .filter((f) => f.endsWith(".json"))
      .sort();
    expect(files.length).toBeGreaterThanOrEqual(4);
    expect(files).toEqual([...PRESET_FILES].sort());
    for (const file of files) {
      const parsed = parseProjectJson(readFileSync(join(dir, file), "utf8"));
      expect(parsed.ok, file).toBe(true);
      if (parsed.ok) {
        expect(projectFormIssues(parsed.project), file).toEqual([]);
      }
    }
  });
});

describe("nextId", () => {
  it("skips existing ids", () => {
    expect(nextId("item", [])).toBe("item-1");
    expect(nextId("item", ["item-1", "item-2"])).toBe("item-3");
  });
});
