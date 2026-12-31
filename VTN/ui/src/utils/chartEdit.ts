/**
 * The arithmetic behind editing a series on the chart: what a pointer position means for the draft.
 *
 * Kept free of recharts and the DOM so it can be tested with numbers. The chart only turns a pixel
 * into a value or an instant (with the scale it already has); everything after that, snapping and
 * which pattern interval a drawn band is, is here.
 */
import type { EditableSeries } from "./signalDraft";
import type { SeriesEntry } from "./signalRegistry";

const decimalsOf = (step: number) => (String(step).split(".")[1] ?? "").length;

/** `raw` on the signal's step, inside its range. */
export function snapValue(raw: number, entry: Pick<SeriesEntry, "step" | "min" | "max">): number {
  const clamped = Math.min(entry.max, Math.max(entry.min, raw));
  return Number((Math.round(clamped / entry.step) * entry.step).toFixed(decimalsOf(entry.step)));
}

const isRepeating = (d: EditableSeries) => d.recurrence.kind === "forever" || d.recurrence.kind === "span";

/**
 * Which row of the draft's pattern a band drawn at `bandStartMs` is.
 *
 * A repeating series is drawn many times from one pattern, so a drag on any repetition must edit
 * the single row it stands for. A series that does not repeat has only its own times; a band
 * outside them belongs to no row (null).
 */
export function patternIndexOfBand(draft: EditableSeries, bandStartMs: number): number | null {
  const first = draft.intervals[0];
  const last = draft.intervals[draft.intervals.length - 1];
  if (!first || !last) return null;
  const origin = Date.parse(first.start);
  const period = Date.parse(last.end) - origin;
  if (period <= 0) return null;

  const offset = isRepeating(draft)
    ? (((bandStartMs - origin) % period) + period) % period
    : bandStartMs - origin;
  if (offset < 0 || offset >= period) return null;

  const index = draft.intervals.findIndex(
    (r) => offset >= Date.parse(r.start) - origin && offset < Date.parse(r.end) - origin,
  );
  return index === -1 ? null : index;
}
