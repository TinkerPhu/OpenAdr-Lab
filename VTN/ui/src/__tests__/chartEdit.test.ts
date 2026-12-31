import { describe, it, expect } from "vitest";
import { patternIndexOfBand, snapValue } from "../utils/chartEdit";
import { setValue, type EditableSeries, type SignalDraft } from "../utils/signalDraft";
import type { SeriesEntry } from "../utils/signalRegistry";
import { dayPattern } from "../utils/dayPattern";
import { buildSignalRegistry } from "../utils/signalRegistry";

const REGISTRY = buildSignalRegistry([
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "EXPORT_PRICE", units: "KWH", currency: "EUR" },
]);
const PRICE = REGISTRY.PRICE;
const MIDNIGHT = Date.parse("2026-10-18T00:00:00Z");
const HOUR = 3_600_000;
const DAY = 24 * HOUR;

function day(duration: string | null = "P9999Y"): SignalDraft {
  const d = { ...dayPattern(["PRICE"], MIDNIGHT, 60, (_t, at) => 0.1 + (at - MIDNIGHT) / HOUR / 100, "p"), eventName: "tou" };
  return duration === null ? { ...d, recurrence: { kind: "once" } } : d;
}

describe("snapValue", () => {
  it("snaps to the registry step", () => {
    expect(snapValue(0.3047, PRICE)).toBe(0.3);
    expect(snapValue(0.306, PRICE)).toBe(0.31);
  });

  it("clamps to the registered range", () => {
    expect(snapValue(99, PRICE)).toBe(PRICE.max);
    expect(snapValue(-99, PRICE)).toBe(PRICE.min);
  });
});

describe("patternIndexOfBand", () => {
  it("finds the pattern interval a first-day band is", () => {
    expect(patternIndexOfBand(day(), MIDNIGHT + 17 * HOUR)).toBe(17);
  });

  it("maps a band on a later repetition back to the same pattern interval", () => {
    expect(patternIndexOfBand(day(), MIDNIGHT + DAY + 17 * HOUR)).toBe(17);
    expect(patternIndexOfBand(day(), MIDNIGHT + 5 * DAY + 3 * HOUR)).toBe(3);
  });

  it("maps a band before the pattern's first start onto the previous repetition", () => {
    expect(patternIndexOfBand(day(), MIDNIGHT - HOUR)).toBe(23);
  });

  it("does not wrap a series that does not repeat", () => {
    expect(patternIndexOfBand(day(null), MIDNIGHT + 17 * HOUR)).toBe(17);
    expect(patternIndexOfBand(day(null), MIDNIGHT + DAY + HOUR)).toBeNull();
  });

  it("is null for an empty draft", () => {
    expect(patternIndexOfBand({ ...day(), intervals: [] }, MIDNIGHT)).toBeNull();
  });
});

/** A series that is never sent: the steering target, one kW column on an hourly grid. */
const TARGET: SeriesEntry = { label: "Target", unitLabel: "kW", step: 5, min: -500, max: 500, intervalMinutes: 60 };
function target(values: (number | null)[]): EditableSeries {
  return {
    types: ["TARGET"],
    recurrence: { kind: "once" },
    intervals: values.map((v, h) => ({
      start: new Date(MIDNIGHT + h * HOUR).toISOString(),
      end: new Date(MIDNIGHT + (h + 1) * HOUR).toISOString(),
      values: { TARGET: v },
    })),
  };
}

describe("a local series", () => {
  it("setValue_on_a_local_entry_snaps_to_its_step", () => {
    const next = setValue(target([40, 40]), 1, "TARGET", snapValue(43, TARGET));
    expect(next.intervals.map((r) => r.values.TARGET)).toEqual([40, 45]);
  });
});

