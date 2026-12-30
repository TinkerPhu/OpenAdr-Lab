import { describe, expect, it } from "vitest";
import { fleetLowestKw, IMPORT_LIMIT, limitDrafts } from "../utils/advisorLimits";

const H = (h: number) => `2026-12-24T${String(h).padStart(2, "0")}:00:00.000Z`;
const target = [
  { start: H(17), end: H(18), targetKw: 30 },
  { start: H(18), end: H(19), targetKw: 30 },
];
const hours = [
  {
    start: H(17),
    end: H(18),
    vens: [
      { ven: "ven-4", plannedKw: 9, lowestKw: 2, highestKw: 11.04 },
      { ven: "ven-5", plannedKw: 4, lowestKw: -1, highestKw: 7 },
    ],
  },
  { start: H(18), end: H(19), vens: [{ ven: "ven-4", plannedKw: 9, lowestKw: null, highestKw: null }] },
];

describe("limitDrafts", () => {
  it("drafts one limit event per VEN at its highest reachable import, rounded up, its largest where an hour is unknown", () => {
    const got = limitDrafts({ target, vens: ["ven-4"], hours, programID: "prog-1", nowMs: Date.parse(H(9)) });
    if (!got.ok) throw new Error(got.reason);
    expect(got.drafts).toHaveLength(1);
    const d = got.drafts[0].draft;
    expect(d.targets).toEqual(["ven-4"]);
    expect(d.types).toEqual([IMPORT_LIMIT]);
    expect(d.intervals.map((i) => i.values[IMPORT_LIMIT])).toEqual([11.1, 11.1]);
  });

  it("limitDrafts_drafts_one_common_event_for_every_steered_VEN_at_the_most_any_could_import", () => {
    const got = limitDrafts({ target, vens: [], hours, programID: "p", nowMs: 0, common: true });
    if (!got.ok) throw new Error(got.reason);
    expect(got.drafts).toHaveLength(1);
    expect(got.drafts[0].ven).toBe("");
    expect(got.drafts[0].draft.targets).toEqual([]);
    expect(got.drafts[0].draft.eventName).toContain("common limit");
    expect(got.drafts[0].draft.intervals.map((i) => i.values[IMPORT_LIMIT])).toEqual([11.1, 11.1]);
  });

  it("drafts for every VEN the flexibility names when no VEN is picked", () => {
    const got = limitDrafts({ target, vens: [], hours, programID: "p", nowMs: 0 });
    expect(got.ok && got.drafts.map((d) => d.ven)).toEqual(["ven-4", "ven-5"]);
  });

  it("refuses a VEN that reports no flexibility, and a missing target", () => {
    const none = limitDrafts({ target, vens: ["ven-9"], hours, programID: "p", nowMs: 0 });
    expect(none).toEqual({ ok: false, reason: "ven-9 reports no flexibility yet, so it cannot be limited." });
    expect(limitDrafts({ target: [], vens: [], hours, programID: "p", nowMs: 0 }).ok).toBe(false);
  });
});

describe("fleetLowestKw", () => {
  it("sums the VENs' lowest reachable power only for hours where every VEN is known", () => {
    expect([...fleetLowestKw(hours)]).toEqual([[H(17), 1]]);
  });
});
