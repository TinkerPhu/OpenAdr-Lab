/**
 * The steering target as an editable series, so the chart's drag layer and the per-hour up and
 * down controls edit it with the same functions a signal draft uses (`signalDraft`, `chartEdit`).
 *
 * The target is never sent to a VEN: its column has a local entry and no wire facts. Converting
 * back gives the slots the BFF stores (`steering_target`).
 */
import type { TargetSlot } from "../api/types";
import type { EditableSeries } from "./signalDraft";
import type { SeriesEntry } from "./signalRegistry";

/** The target's one value column. */
export const TARGET_KEY = "TARGET";

/** The steps the up and down controls offer, kW. */
export const TARGET_STEPS_KW = [1, 5, 10] as const;

/** How the target is edited: kW, on the chosen step, within any lab fleet's reach. */
export function targetEntry(stepKw: number): SeriesEntry {
  return { label: "Target", unitLabel: "kW", step: stepKw, min: -1000, max: 1000, intervalMinutes: 60 };
}

export function targetSeries(slots: TargetSlot[]): EditableSeries {
  return {
    types: [TARGET_KEY],
    recurrence: { kind: "once" },
    intervals: slots.map((s) => ({ start: s.start, end: s.end, values: { [TARGET_KEY]: s.targetKw } })),
  };
}

/** The series back as stored slots; an emptied cell keeps 0 kW, since a target has no gap. */
export function targetSlots(series: EditableSeries): TargetSlot[] {
  return series.intervals.map((r) => ({ start: r.start, end: r.end, targetKw: r.values[TARGET_KEY] ?? 0 }));
}

/** The target drawn as bands, one per slot, for the drag layer. */
export function targetBands(series: EditableSeries) {
  return series.intervals.map((r) => ({
    payloadType: TARGET_KEY,
    from: r.start,
    to: r.end,
    value: r.values[TARGET_KEY] ?? null,
  }));
}
