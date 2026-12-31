/**
 * The Steering editor's one shape of series: a 24-hour pattern that repeats every day forever, in
 * intervals of 60 or 15 minutes, starting at the interval that holds now.
 *
 * Why one shape: a tariff with a fixed date runs out while an experiment is still going on, and a
 * daily pattern lets every 48-hour chart show the same day twice. The rows start at now and move
 * with it (`rotateToNow`): the interval that has passed goes to the end, a day later, with the same
 * value, so the event published from it says exactly what the one before said.
 *
 * It also owns the page's one **selection**: a set of time slices of the day, each a quarter hour
 * of the UTC day (0..95). A slice is a time of day, not an instant, because the pattern repeats:
 * selecting 14:00 on the editor selects it on both days of every chart, and an hour of the plan
 * selects the rows of that hour whether they are 60 or 15 minutes long. UTC, not local time,
 * because a receiver repeats the pattern by 24 hours of elapsed time (`P9999Y`,
 * `lab_core::event_timing::timed_intervals`).
 */
import type { DraftInterval, EditableSeries, SignalDraft } from "./signalDraft";

export const DAY_MS = 24 * 3_600_000;
export const QUARTER_MS = 15 * 60_000;
/** The interval lengths the editor offers, in minutes. */
export const PATTERN_MINUTES = [60, 15] as const;
export type PatternMinutes = (typeof PATTERN_MINUTES)[number];

/** Time slices of the day: quarter hours of the UTC day, 0..95. */
export type Slices = ReadonlySet<number>;
export const NO_SLICES: Slices = new Set();

const ms = (iso: string) => Date.parse(iso);
const iso = (t: number) => new Date(t).toISOString();
const mod = (a: number, n: number) => ((a % n) + n) % n;

/** The slice of the day that holds `atMs`. */
export const sliceOf = (atMs: number) => Math.floor(mod(atMs, DAY_MS) / QUARTER_MS);

/** The slices `[fromMs, toMs)` covers, each once, at most a day of them. */
export function slicesOf(fromMs: number, toMs: number): number[] {
  const out: number[] = [];
  const first = Math.floor(fromMs / QUARTER_MS) * QUARTER_MS;
  for (let t = first; t < toMs && out.length < DAY_MS / QUARTER_MS; t += QUARTER_MS) {
    out.push(sliceOf(t));
  }
  return out;
}

/** The start of the `minutes`-long interval that holds `nowMs`. */
export const intervalStartMs = (nowMs: number, minutes: number) =>
  Math.floor(nowMs / (minutes * 60_000)) * minutes * 60_000;

/** The length of a pattern's intervals, in minutes (its first row's). */
export function patternMinutes(draft: EditableSeries): number {
  const first = draft.intervals[0];
  return first ? Math.round((ms(first.end) - ms(first.start)) / 60_000) : 60;
}

/**
 * A daily pattern for `types` from the interval holding `nowMs`: 24 h of `minutes`-long rows, each
 * cell `valueAt(type, rowStartMs)`, repeating forever.
 */
export function dayPattern(
  types: string[],
  nowMs: number,
  minutes: number,
  valueAt: (type: string, atMs: number) => number | null,
  programID = "",
): SignalDraft {
  const length = minutes * 60_000;
  const start = intervalStartMs(nowMs, minutes);
  const intervals: DraftInterval[] = Array.from({ length: DAY_MS / length }, (_, i) => {
    const s = start + i * length;
    return {
      start: iso(s),
      end: iso(s + length),
      values: Object.fromEntries(types.map((t) => [t, valueAt(t, s)])),
    };
  });
  return { programID, eventName: "", targets: [], types: [...types], intervals, recurrence: { kind: "forever" } };
}

/**
 * The value of `type` the pattern gives at `atMs`: the row whose time of day holds it, on any day.
 * Null when no row does.
 */
export function patternValueAt(draft: EditableSeries, type: string, atMs: number): number | null {
  const row = patternRowAt(draft, atMs);
  return row === null ? null : (draft.intervals[row].values[type] ?? null);
}

/** The row whose time of day holds `atMs`, on any day; null when none does. */
export function patternRowAt(draft: EditableSeries, atMs: number): number | null {
  const first = draft.intervals[0];
  if (!first) return null;
  const offset = mod(atMs - ms(first.start), DAY_MS);
  const t = ms(first.start) + offset;
  const row = draft.intervals.findIndex((r) => ms(r.start) <= t && t < ms(r.end));
  return row < 0 ? null : row;
}

/**
 * The pattern moved on to start at the interval holding `nowMs`: every row that has ended goes to
 * the end, a day later, with its values. The repetition it declares is unchanged. Returns the same
 * object when the first row still holds now.
 */
export function rotateToNow<S extends EditableSeries>(draft: S, nowMs: number): S {
  const first = draft.intervals[0];
  if (!first || ms(first.end) > nowMs) return draft;
  const days = Math.floor((nowMs - ms(first.start)) / DAY_MS);
  const shifted = draft.intervals.map((r) => ({
    ...r,
    start: iso(ms(r.start) + days * DAY_MS),
    end: iso(ms(r.end) + days * DAY_MS),
  }));
  const passed = shifted.filter((r) => ms(r.end) <= nowMs);
  const ahead = shifted.filter((r) => ms(r.end) > nowMs);
  const moved = passed.map((r) => ({ ...r, start: iso(ms(r.start) + DAY_MS), end: iso(ms(r.end) + DAY_MS) }));
  return { ...draft, intervals: [...ahead, ...moved] };
}

/**
 * The pattern in rows of `minutes`, from the interval holding `nowMs`. A row takes the mean of what
 * the old pattern gave over its quarters (so four 15-minute prices become their hour's mean, and an
 * hour becomes four equal quarters); a row any of whose quarters is empty is empty.
 */
export function withPatternMinutes(draft: SignalDraft, minutes: number, nowMs: number): SignalDraft {
  const next = dayPattern(draft.types, nowMs, minutes, (type, atMs) => {
    const values: number[] = [];
    for (let t = atMs; t < atMs + minutes * 60_000; t += QUARTER_MS) {
      const v = patternValueAt(draft, type, t);
      if (v === null) return null;
      values.push(v);
    }
    const mean = values.reduce((a, b) => a + b, 0) / values.length;
    return Math.round(mean * 1e6) / 1e6;
  });
  return { ...draft, intervals: next.intervals };
}

/** The slices the given rows cover. */
export function slicesOfRows(draft: EditableSeries, rows: number[]): number[] {
  return rows.flatMap((i) => {
    const r = draft.intervals[i];
    return r ? slicesOf(ms(r.start), ms(r.end)) : [];
  });
}

/** The rows that cover at least one of `slices`. */
export function rowsInSlices(draft: EditableSeries, slices: Slices): number[] {
  if (slices.size === 0) return [];
  return draft.intervals.flatMap((r, i) =>
    slicesOf(ms(r.start), ms(r.end)).some((s) => slices.has(s)) ? [i] : [],
  );
}

/** How a gesture changes the selection: a plain click replaces it, Shift adds, Ctrl (Cmd) toggles. */
export type SelectMode = "replace" | "add" | "toggle";
export const selectModeOf = (keys: { shiftKey: boolean; ctrlKey: boolean; metaKey?: boolean }): SelectMode =>
  keys.ctrlKey || keys.metaKey ? "toggle" : keys.shiftKey ? "add" : "replace";

/** The slices of the whole hours from the one holding `fromMs` to the one holding `toMs`: a click or drag on a plan. */
export function hourSlices(fromMs: number, toMs: number): number[] {
  const hour = 3_600_000;
  return slicesOf(Math.floor(fromMs / hour) * hour, Math.floor(toMs / hour) * hour + hour);
}

/** `slices` plus `add`, or with `add` toggled (Ctrl-click), as a new set. */
export function withSlices(slices: Slices, add: number[], mode: SelectMode): Slices {
  if (mode === "replace") return new Set(add);
  const next = new Set(slices);
  const allIn = add.every((s) => next.has(s));
  for (const s of add) {
    if (mode === "toggle" && allIn) next.delete(s);
    else next.add(s);
  }
  return next;
}

/** The selected time inside `[tMin, tMax)`, as merged ranges: what a chart shades, on every day. */
export function sliceRanges(slices: Slices, tMin: number, tMax: number): { from: number; to: number }[] {
  const out: { from: number; to: number }[] = [];
  if (slices.size === 0) return out;
  for (let t = Math.floor(tMin / QUARTER_MS) * QUARTER_MS; t < tMax; t += QUARTER_MS) {
    if (!slices.has(sliceOf(t))) continue;
    const from = Math.max(t, tMin);
    const to = Math.min(t + QUARTER_MS, tMax);
    const last = out[out.length - 1];
    if (last && last.to === from) last.to = to;
    else out.push({ from, to });
  }
  return out;
}
