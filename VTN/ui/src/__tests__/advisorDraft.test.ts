import { describe, expect, it } from "vitest";
import { advisorDraft } from "../utils/advisorDraft";
import { buildSignalRegistry } from "../utils/signalRegistry";
import { toEventInput } from "../utils/signalDraft";
import type { FleetSignals, SignalBand, VtnEvent } from "../api/types";

const REGISTRY = buildSignalRegistry([
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "EXPORT_PRICE", units: "KWH", currency: "EUR" },
]);
const H = (h: number) => `2026-12-24T${String(h).padStart(2, "0")}:00:00.000Z`;
const band = (h0: number, h1: number, payloadType: string, value: number, eventID = "ev-tou"): SignalBand => ({
  from: H(h0),
  to: H(h1),
  eventID,
  eventName: "tou",
  payloadType,
  value,
});
const TOU = [band(16, 18, "PRICE", 0.3), band(18, 20, "PRICE", 0.4), band(16, 20, "EXPORT_PRICE", 0.08)];
const signals = (vens: Record<string, SignalBand[]>): FleetSignals => ({
  from: H(9),
  to: H(23),
  rejectedEvents: 0,
  vens: Object.entries(vens).map(([venName, bands]) => ({ venName, bands })),
});
const EVENTS = [{ id: "ev-tou", programID: "prog-tou", eventName: "tou", priority: 5, intervals: [] }] as unknown as VtnEvent[];
const target = [17, 18, 19].map((h) => ({ start: H(h), end: H(h + 1), targetKw: 40 }));

const build = (over: Partial<Parameters<typeof advisorDraft>[0]> = {}) =>
  advisorDraft({
    target,
    vens: ["ven-4", "ven-5"],
    signals: signals({ "ven-4": TOU, "ven-5": TOU, "ven-6": [band(16, 20, "PRICE", 0.2, "ev-other")] }),
    events: EVENTS,
    registry: REGISTRY,
    nowMs: Date.parse(H(9)),
    fallbackProgramID: "prog-1",
    ...over,
  });

describe("advisorDraft", () => {
  it("holds the steered VENs' tariff hour by hour over the target, targeted at them, not repeating", () => {
    const d = build();
    if (!d.ok) throw new Error(d.reason);
    expect(d.draft.intervals.map((r) => r.values.PRICE)).toEqual([0.3, 0.4, 0.4]);
    expect(d.draft.intervals.map((r) => r.values.EXPORT_PRICE)).toEqual([0.08, 0.08, 0.08]);
    expect(d.draft.targets).toEqual(["ven-4", "ven-5"]);
    expect(d.draft.recurrence).toEqual({ kind: "once" });
    expect(d.draft.programID).toBe("prog-tou");
    expect(d.mixed).toBe(false);
    // It goes out with the editor's contract.
    const event = toEventInput({ ...d.draft }, REGISTRY, [5]);
    expect(event.priority).toBe(4);
    expect(event.payloadDescriptors).toHaveLength(2);
  });

  it("carries the last announced price past its band, as a tariff holds", () => {
    const d = build({ target: [{ start: H(21), end: H(22), targetKw: 10 }] });
    if (!d.ok) throw new Error(d.reason);
    expect(d.draft.intervals[0].values.PRICE).toBe(0.4);
  });

  it("says when the steered VENs are on more than one tariff", () => {
    const d = build({ vens: ["ven-4", "ven-6"] });
    expect(d.ok && d.mixed).toBe(true);
  });

  it("refuses without a target or without a tariff to start from", () => {
    expect(build({ target: [] })).toEqual({ ok: false, reason: "There is no target to steer to." });
    expect(build({ signals: signals({}) }).ok).toBe(false);
  });

  // GB-79: the daily tariff stopped repeating, so nothing is announced; the VENs plan with their own.
  it("starts from the tariff the VENs plan with where none is announced", () => {
    const assumedBand = (payloadType: string, value: number): SignalBand => ({
      ...band(9, 23, payloadType, value, ""),
      eventName: "assumed by the VEN",
    });
    const d = build({
      signals: signals({}),
      assumed: signals({ "ven-4": [assumedBand("PRICE", 0.18), assumedBand("EXPORT_PRICE", 0.14)] }),
    });
    expect(d.ok).toBe(true);
    if (!d.ok) return;
    expect(d.fromTariff).toContain("the tariff the VENs plan with");
    expect(d.draft.intervals.map((i) => i.values.PRICE)).toEqual([0.18, 0.18, 0.18]);
    expect(d.draft.intervals[0].values.EXPORT_PRICE).toBe(0.14);
    expect(d.draft.programID).toBe("prog-1");
  });
});
