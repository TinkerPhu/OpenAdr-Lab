import { describe, it, expect } from "vitest";
import { CELL_OPERATIONS, applyCellOperation } from "../utils/cellOperations";
import { dayPattern } from "../utils/dayPattern";
import { buildSignalRegistry } from "../utils/signalRegistry";

const REGISTRY = buildSignalRegistry([
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "EXPORT_PRICE", units: "KWH", currency: "EUR" },
]);
const MIDNIGHT = Date.parse("2026-10-18T00:00:00Z");
const tariff = () => dayPattern(["PRICE", "EXPORT_PRICE"], MIDNIGHT, 60, (t) => (t === "PRICE" ? 0.2 : 0.05));
const prices = (d: ReturnType<typeof tariff>, t: string) => d.intervals.slice(0, 4).map((r) => r.values[t]);

describe("applyCellOperation", () => {
  it("applyCellOperation_sets_adds_and_gains_only_the_selected_columns_of_the_chosen_signal", () => {
    const set = applyCellOperation(tariff(), ["PRICE"], [1, 2], "set", 0.3, REGISTRY);
    expect(prices(set, "PRICE")).toEqual([0.2, 0.3, 0.3, 0.2]);
    expect(prices(set, "EXPORT_PRICE")).toEqual([0.05, 0.05, 0.05, 0.05]);
    const add = applyCellOperation(tariff(), ["PRICE"], [0, 3], "add", 0.05, REGISTRY);
    expect(prices(add, "PRICE")).toEqual([0.25, 0.2, 0.2, 0.25]);
    const gain = applyCellOperation(tariff(), ["PRICE"], [2], "gain", 1.5, REGISTRY);
    expect(prices(gain, "PRICE")).toEqual([0.2, 0.2, 0.3, 0.2]);
  });

  it("applyCellOperation_on_every_signal_changes_both_rows", () => {
    const d = applyCellOperation(tariff(), ["PRICE", "EXPORT_PRICE"], [0], "add", 0.01, REGISTRY);
    expect(d.intervals[0].values).toEqual({ PRICE: 0.21, EXPORT_PRICE: 0.06 });
  });

  it("applyCellOperation_snaps_to_the_step_and_keeps_inside_the_range", () => {
    // 0.2 × 1.1 is 0.22000000000000003 in binary; the editor's step (0.01) gives 0.22.
    const gain = applyCellOperation(tariff(), ["PRICE"], [0], "gain", 1.1, REGISTRY);
    expect(gain.intervals[0].values.PRICE).toBe(0.22);
    const below = applyCellOperation(tariff(), ["PRICE"], [0], "add", -100, REGISTRY);
    expect(below.intervals[0].values.PRICE).toBe(REGISTRY.PRICE.min);
  });

  it("applyCellOperation_leaves_an_empty_cell_empty_unless_it_is_set", () => {
    const d = applyCellOperation(tariff(), ["PRICE"], [0], "set", null, REGISTRY);
    expect(applyCellOperation(d, ["PRICE"], [0], "add", 0.1, REGISTRY).intervals[0].values.PRICE).toBeNull();
    expect(applyCellOperation(d, ["PRICE"], [0], "set", 0.1, REGISTRY).intervals[0].values.PRICE).toBe(0.1);
  });

  it("CELL_OPERATIONS_name_set_add_and_gain_in_that_order", () => {
    expect(Object.values(CELL_OPERATIONS).map((o) => o.label)).toEqual(["Set", "Add", "Gain ×"]);
  });
});
