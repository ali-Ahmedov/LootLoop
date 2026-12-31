import { describe, expect, it } from "vitest";
import { histogramBins, inspectV2Project } from "./v2";

describe("histogramBins", () => {
  it("buckets a uniform series", () => {
    const bins = histogramBins([0, 1, 2, 3, 4, 5, 6, 7, 8, 9], 5);
    expect(bins).toHaveLength(5);
    expect(bins.map((bin) => bin.count)).toEqual([2, 2, 2, 2, 2]);
    expect(bins[0].lo).toBe(0);
    expect(bins[4].hi).toBeCloseTo(9);
  });

  it("puts the maximum in the last bin", () => {
    const bins = histogramBins([0, 10], 2);
    expect(bins.map((bin) => bin.count)).toEqual([1, 1]);
  });

  it("collapses a constant series to one bin", () => {
    expect(histogramBins([7, 7, 7])).toEqual([{ lo: 7, hi: 7, count: 3 }]);
  });

  it("returns no bins for empty or non-finite input", () => {
    expect(histogramBins([])).toEqual([]);
    expect(histogramBins([Number.NaN, Number.POSITIVE_INFINITY])).toEqual([]);
  });
});

describe("inspectV2Project", () => {
  it("summarizes entities and subsystems", () => {
    const json = JSON.stringify({
      project: {
        entity_defs: [{ id: "customer" }, { id: "machine" }],
        entity_instances: [{}, {}, {}],
        subsystems: [{ id: "trading" }],
      },
    });
    expect(inspectV2Project(json)).toEqual({
      entityDefs: ["customer", "machine"],
      entityCount: 3,
      subsystems: ["trading"],
    });
  });

  it("returns null for invalid JSON", () => {
    expect(inspectV2Project("not json")).toBeNull();
    expect(inspectV2Project("{}")).toBeNull();
  });
});
