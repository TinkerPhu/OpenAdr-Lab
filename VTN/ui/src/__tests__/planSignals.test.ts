import { describe, expect, it } from "vitest";
import type { FleetSignals, SignalBand } from "../api/types";
import { planSignals, vensLabel } from "../utils/planSignals";
import { inForceGroups, inForcePatternValue, inForceValue } from "../utils/currentSignals";
import { TARIFF_KIND } from "../utils/signalKinds";

const T0 = Date.parse("2026-12-31T12:00:00Z");
const HOUR = 3_600_000;
const iso = (ms: number) => new Date(ms).toISOString();

const band = (payloadType: string, value: number, h0: number, h1: number, eventID = "ev"): SignalBand => ({
  from: iso(T0 + h0 * HOUR),
  to: iso(T0 + h1 * HOUR),
  eventID,
  eventName: eventID,
  payloadType,
  value,
});
const signals = (vens: { venName: string; bands: SignalBand[] }[]): FleetSignals => ({
  from: iso(T0),
  to: iso(T0 + 4 * HOUR),
  vens,
  rejectedEvents: 0,
});
const priced = (price: number, eventID = "ev") => [
  band("PRICE", price, 0, 4, eventID),
  band("EXPORT_PRICE", 0.05, 0, 4, eventID),
];

describe("planSignals", () => {
  const now = signals([
    { venName: "ven-1", bands: [...priced(0.3), band("IMPORT_CAPACITY_LIMIT", 5, 0, 4)] },
    { venName: "ven-2", bands: [...priced(0.3), band("IMPORT_CAPACITY_LIMIT", 3, 0, 4)] },
  ]);
  const before = signals([
    { venName: "ven-1", bands: priced(0.2) },
    { venName: "ven-2", bands: priced(0.4) },
  ]);

  it("planSignals_draws_one_price_pair_per_tariff_group_and_the_limit_sum_for_each_plan", () => {
    const got = planSignals([], now, before, [], T0, T0, T0 + 4 * HOUR);
    const keys = got.lines.map((l) => [l.key, l.plan, l.axis]);
    // Now: one group (both VENs at 0.30), its price pair, and the import limit sum.
    expect(keys).toContainEqual(["Import price, ven-1, ven-2", "now", "price"]);
    expect(keys).toContainEqual(["Export price, ven-1, ven-2", "now", "price"]);
    expect(keys).toContainEqual(["Import limit (sum)", "now", "kw"]);
    // Before: two groups, each its own pair; no limit, so no limit line.
    expect(keys).toContainEqual(["Import price, ven-1 (before)", "before", "price"]);
    expect(keys).toContainEqual(["Import price, ven-2 (before)", "before", "price"]);
    expect(keys.some(([k]) => k === "Import limit (sum) (before)")).toBe(false);
    // A limit no VEN set offers no toggle.
    expect(got.toggles.map((t) => t.id)).not.toContain("limit:EXPORT_CAPACITY_LIMIT");
    const first = got.rows.find((r) => r.ts === T0)?.values ?? {};
    expect(first["Import limit (sum)"]).toBe(8);
  });

  it("planSignals_carries_a_price_into_rows_between_its_steps", () => {
    const planRows = [{ ts: T0 + 30 * 60_000, values: { "Net import": 2 } }];
    const got = planSignals(planRows, now, undefined, [], T0, T0, T0 + 4 * HOUR);
    const row = got.rows.find((r) => r.ts === planRows[0].ts)?.values ?? {};
    expect(row["Import price, ven-1, ven-2"]).toBe(0.3);
    expect(row["Net import"]).toBe(2);
  });

  it("planSignals_draws_only_the_chosen_VENs", () => {
    const got = planSignals([], before, undefined, ["ven-2"], T0, T0, T0 + 4 * HOUR);
    expect(got.lines.map((l) => l.key)).toEqual(["Import price, ven-2", "Export price, ven-2"]);
  });

  it("vensLabel_names_up_to_three_VENs_then_counts", () => {
    expect(vensLabel(["a", "b"])).toBe("a, b");
    expect(vensLabel(["a", "b", "c", "d"])).toBe("a, … (4 VENs)");
  });
});

describe("inForcePatternValue", () => {
  it("inForcePatternValue_fills_an_hour_nothing_holds_today_from_the_same_time_tomorrow", () => {
    // A daily tariff that begins in two hours, as the VENs receive it: today's first hours are open.
    const announced = signals([
      { venName: "ven-1", bands: [band("PRICE", 0.3, 2, 24, "a"), band("PRICE", 0.4, 24, 26, "a")] },
    ]);
    const [g] = inForceGroups(announced, undefined, [], T0, TARIFF_KIND);
    expect(inForceValue(g, "PRICE", T0 + 0.5 * HOUR, TARIFF_KIND)).toBeNull();
    expect(inForcePatternValue(g, "PRICE", T0 + 0.5 * HOUR, TARIFF_KIND)).toBe(0.4);
    expect(inForcePatternValue(g, "PRICE", T0 + 3 * HOUR, TARIFF_KIND)).toBe(0.3);
  });
});

describe("inForceGroups", () => {
  it("inForceGroups_offers_each_distinct_tariff_with_its_VENs_and_what_unannounced_VENs_plan_with", () => {
    const announced = signals([
      { venName: "ven-1", bands: priced(0.3, "a") },
      { venName: "ven-2", bands: priced(0.3, "a") },
      { venName: "ven-3", bands: priced(0.5, "b") },
    ]);
    const planned = signals([
      { venName: "ven-1", bands: priced(0.3) },
      { venName: "ven-2", bands: priced(0.3) },
      { venName: "ven-3", bands: priced(0.5) },
      { venName: "ven-4", bands: priced(0.25) },
    ]);
    const got = inForceGroups(announced, planned, [], T0, TARIFF_KIND);
    expect(got.map((g) => [g.vens, g.source])).toEqual([
      [["ven-1", "ven-2"], "announced"],
      [["ven-3"], "announced"],
      [["ven-4"], "planned"],
    ]);
    expect(inForceValue(got[2], "PRICE", T0 + HOUR, TARIFF_KIND)).toBe(0.25);
    // Only the chosen VENs are offered.
    expect(inForceGroups(announced, planned, ["ven-3"], T0, TARIFF_KIND).map((g) => g.vens)).toEqual([["ven-3"]]);
  });

  it("inForceValue_fills_an_hour_the_announcement_leaves_open_with_what_the_VEN_planned_with", () => {
    const announced = signals([{ venName: "ven-1", bands: [band("PRICE", 0.3, 2, 4, "a")] }]);
    const planned = signals([{ venName: "ven-1", bands: [band("PRICE", 0.2, 0, 4)] }]);
    const [g] = inForceGroups(announced, planned, [], T0, TARIFF_KIND);
    expect(inForceValue(g, "PRICE", T0 + 0.5 * HOUR, TARIFF_KIND)).toBe(0.2);
    expect(inForceValue(g, "PRICE", T0 + 2.5 * HOUR, TARIFF_KIND)).toBe(0.3);
  });
});
