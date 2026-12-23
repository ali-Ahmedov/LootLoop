import { describe, expect, it } from "vitest";
import { emptyProject, nextId, type Project } from "./model";
import { parseProjectJson, projectFormIssues } from "./project";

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

describe("nextId", () => {
  it("skips existing ids", () => {
    expect(nextId("item", [])).toBe("item-1");
    expect(nextId("item", ["item-1", "item-2"])).toBe("item-3");
  });
});
