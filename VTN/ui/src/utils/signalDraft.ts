/**
 * The workbench's draft: the one state every input mode edits.
 *
 * A draft is a pattern of intervals — never an expansion — plus how it repeats.
 * The grid edits it today; the chart and the operators edit it next, through the
 * same functions, so there is no second state to keep in step. Every function
 * here is pure and returns a new draft.
 *
 * What this module deliberately does not know:
 *   - what a signal's unit is or what range is sane — it takes a
 *     `SignalRegistryEntry` for each type it carries;
 *   - when interval *i* of a stored event runs — `draftFromPattern` is handed
 *     intervals the BFF already timed with `lab_core::event_timing`;
 *   - how a recurrence unfolds — the BFF's preview does that with the same rule
 *     the VEN plans against.
 */
import type { EventInput, EventPayloadDescriptor, PatternInterval } from "../api/types";
import {
  durationFromRecurrence,
  formatIsoDuration,
  recurrenceFromDuration,
  type Recurrence,
} from "./recurrence";
import { lookupSignal, type SignalRegistry } from "./signalRegistry";

export interface DraftInterval {
  start: string;
  end: string;
  /** One cell per signal the draft carries; null is an empty or unreadable cell. */
  values: Record<string, number | null>;
}

/**
 * What every input mode edits: a pattern of intervals with one value column per key, and how it
 * repeats. A signal draft is one (its keys are payload types); the steering target is another
 * (one local column, never repeating). The edit functions below take any of them.
 */
export interface EditableSeries {
  /** The value columns this series carries, in column order. */
  types: string[];
  intervals: DraftInterval[];
  recurrence: Recurrence;
}

export interface SignalDraft extends EditableSeries {
  sourceEventID?: string;
  programID: string;
  eventName: string;
  targets: string[];
}

export type { PatternInterval };

export interface SourceEvent {
  id?: string;
  programID: string | null;
  eventName: string | null;
  duration?: string | null;
  priority?: number | null;
  targets?: string[] | null;
}

export type DraftIssueCode =
  | "empty"
  | "value"
  | "range"
  | "period"
  | "overlap"
  | "gap"
  | "recurrence";

export interface DraftIssue {
  code: DraftIssueCode;
  /** Row the issue sits on, when it has one. */
  row?: number;
  /** The signal column it sits in, for a cell issue. */
  type?: string;
  message: string;
}

const ms = (iso: string) => Date.parse(iso);
const hhmmUtc = (iso: string) => `${new Date(iso).toISOString().slice(11, 16)} UTC`;

/** The payload types a stored event's `intervals` carry, once each, in order of appearance. */
export function eventPayloadTypes(intervals: unknown): string[] {
  if (!Array.isArray(intervals)) return [];
  const types: string[] = [];
  for (const iv of intervals) {
    const payloads = (iv as { payloads?: unknown })?.payloads;
    if (!Array.isArray(payloads)) continue;
    for (const p of payloads) {
      const type = (p as { type?: unknown })?.type;
      if (typeof type === "string" && !types.includes(type)) types.push(type);
    }
  }
  return types;
}

export function draftFromPattern(
  event: SourceEvent,
  pattern: PatternInterval[],
  registry: SignalRegistry,
): SignalDraft {
  const types: string[] = [];
  for (const iv of pattern) {
    for (const p of iv.payloads) {
      if (!types.includes(p.type)) {
        lookupSignal(registry, p.type); // refuse a type the editor cannot declare
        types.push(p.type);
      }
    }
  }
  const intervals: DraftInterval[] = pattern.map((iv) => ({
    start: iv.start,
    end: iv.end,
    values: Object.fromEntries(
      types.map((t) => [t, iv.payloads.find((p) => p.type === t)?.value ?? null]),
    ),
  }));
  const recurrence =
    intervals.length === 0
      ? ({ kind: "once" } as const)
      : recurrenceFromDuration(
          event.duration,
          new Date(intervals[0].start),
          new Date(intervals[intervals.length - 1].end),
        );
  return {
    sourceEventID: event.id,
    programID: event.programID ?? "",
    eventName: event.eventName ?? "",
    targets: event.targets ?? [],
    types,
    intervals,
    recurrence,
  };
}

/**
 * An empty draft of `rows` intervals for `types`, each `lookupSignal(...).intervalMinutes` long and
 * starting at `startIso`: the start for a signal no event carries yet (a first capacity limit).
 * It does not repeat. The cells are empty, so validation names them until they are filled.
 */
export function newDraft(
  types: string[],
  startIso: string,
  rows: number,
  registry: SignalRegistry,
  programID = "",
): SignalDraft {
  const minutes = Math.min(...types.map((t) => lookupSignal(registry, t).intervalMinutes));
  const start = ms(startIso);
  const length = minutes * 60_000;
  return {
    programID,
    eventName: "",
    targets: [],
    types: [...types],
    recurrence: { kind: "once" },
    intervals: Array.from({ length: rows }, (_, i) => ({
      start: new Date(start + i * length).toISOString(),
      end: new Date(start + (i + 1) * length).toISOString(),
      values: Object.fromEntries(types.map((t) => [t, null])),
    })),
  };
}

const DAY_MS = 24 * 3_600_000;

/**
 * The draft with its pattern cut or extended to `hours`: the length a repetition shifts by, so a
 * 24-hour pattern repeats daily and a 48-hour one every two days. Rows past the new end are dropped;
 * new rows continue at the last row's length, empty, so validation names them until filled. A
 * span's duration is read again against the new pattern (it may now truncate it, or no longer).
 */
export function withPatternHours(draft: SignalDraft, hours: number): SignalDraft {
  const rows = draft.intervals;
  if (rows.length === 0 || !(hours > 0)) return draft;
  const first = ms(rows[0].start);
  const end = first + hours * 3_600_000;
  const kept = rows.filter((r) => ms(r.start) < end).map((r) => (ms(r.end) > end ? { ...r, end: new Date(end).toISOString() } : r));
  const step = ms(rows[rows.length - 1].end) - ms(rows[rows.length - 1].start);
  const intervals = [...kept];
  while (intervals.length > 0 && ms(intervals[intervals.length - 1].end) < end) {
    const s = ms(intervals[intervals.length - 1].end);
    intervals.push({
      start: new Date(s).toISOString(),
      end: new Date(Math.min(s + step, end)).toISOString(),
      values: Object.fromEntries(draft.types.map((t) => [t, null])),
    });
  }
  const recurrence =
    draft.recurrence.kind === "once" || draft.recurrence.kind === "forever"
      ? draft.recurrence
      : recurrenceFromDuration("duration" in draft.recurrence ? draft.recurrence.duration : null, new Date(first), new Date(end));
  return { ...draft, intervals, recurrence };
}

/**
 * A draft whose pattern began before `nowMs`, moved forward by whole periods so it starts in the
 * occurrence that is current: a daily tariff loaded from a September event starts today at the
 * same time of day. The period is the pattern's own length when it repeats; a pattern that runs
 * once moves by whole days until it ends after `nowMs`. A draft that starts at or after `nowMs`
 * is returned as it is (the same object).
 *
 * Why: receivers expand a repetition from its first interval and stop after
 * `MAX_LOOPED_INTERVALS` (the preview's `truncated`), so an old start spends the expansion on
 * the past and the window the operator looks at gets none of it.
 */
export function shiftToNow<S extends EditableSeries>(draft: S, nowMs: number): S {
  const first = draft.intervals[0];
  const last = draft.intervals[draft.intervals.length - 1];
  if (!first || ms(first.start) >= nowMs) return draft;
  const start = ms(first.start);
  const end = ms(last.end);
  const once = draft.recurrence.kind === "once";
  const period = once ? DAY_MS : end - start;
  if (period <= 0) return draft;
  const periods = once
    ? end > nowMs
      ? 0
      : Math.floor((nowMs - end) / period) + 1
    : Math.floor((nowMs - start) / period);
  if (periods <= 0) return draft;
  const by = periods * period;
  const moved = (iso: string) => new Date(ms(iso) + by).toISOString();
  return {
    ...draft,
    intervals: draft.intervals.map((r) => ({ ...r, start: moved(r.start), end: moved(r.end) })),
  };
}

function withRow<S extends EditableSeries>(
  draft: S,
  row: number,
  change: (r: DraftInterval) => DraftInterval,
): S {
  return { ...draft, intervals: draft.intervals.map((r, i) => (i === row ? change(r) : r)) };
}

export function setValue<S extends EditableSeries>(
  draft: S,
  row: number,
  type: string,
  value: number | null,
): S {
  return withRow(draft, row, (r) => ({ ...r, values: { ...r.values, [type]: value } }));
}

/** Sets `type` to `value` on rows `fromRow..toRow`, inclusive — fill-down and "set selection". */
export function fillRange<S extends EditableSeries>(
  draft: S,
  type: string,
  fromRow: number,
  toRow: number,
  value: number | null,
): S {
  return {
    ...draft,
    intervals: draft.intervals.map((r, i) =>
      i >= fromRow && i <= toRow ? { ...r, values: { ...r.values, [type]: value } } : r,
    ),
  };
}

function parseCell(token: string): number | null {
  const t = token.trim();
  if (t === "") return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}

/**
 * Pastes spreadsheet text at (`startRow`, the `startTypeIndex`-th signal).
 *
 * Lines are rows; columns split on a tab, else a comma or semicolon (so a CSV
 * and a spreadsheet selection both work; a decimal comma is not supported, since
 * it cannot be told from a separator). Past the last row the grid is extended
 * with intervals of the last row's length, so a pasted day-ahead series never
 * needs rows to be added first. A token that is not a number becomes an empty
 * cell, which validation then names.
 */
export function pasteRows<S extends EditableSeries>(
  draft: S,
  startRow: number,
  startTypeIndex: number,
  text: string,
): S {
  const lines = text.split(/\r?\n/);
  while (lines.length > 0 && lines[lines.length - 1].trim() === "") lines.pop();

  let intervals = draft.intervals;
  for (let n = 0; n < lines.length; n++) {
    const row = startRow + n;
    if (row >= intervals.length) {
      const last = intervals[intervals.length - 1];
      if (!last) break;
      intervals = [
        ...intervals,
        {
          start: last.end,
          end: new Date(ms(last.end) + (ms(last.end) - ms(last.start))).toISOString(),
          values: Object.fromEntries(draft.types.map((t) => [t, null])),
        },
      ];
    }
    const tokens = lines[n].split(lines[n].includes("\t") ? "\t" : /[,;]/);
    const values = { ...intervals[row].values };
    tokens.forEach((token, col) => {
      const type = draft.types[startTypeIndex + col];
      if (type !== undefined) values[type] = parseCell(token);
    });
    intervals = intervals.map((r, i) => (i === row ? { ...r, values } : r));
  }
  return { ...draft, intervals };
}

const REPEATING = new Set(["forever", "span"]);

export function validateDraft(draft: SignalDraft, registry: SignalRegistry): DraftIssue[] {
  const issues: DraftIssue[] = [];
  if (draft.intervals.length === 0) {
    return [{ code: "empty", message: "The series has no intervals." }];
  }
  if (draft.recurrence.kind === "invalid") {
    issues.push({
      code: "recurrence",
      message: `"${draft.recurrence.duration}" is not an ISO 8601 duration.`,
    });
  }
  draft.intervals.forEach((r, row) => {
    for (const type of draft.types) {
      const v = r.values[type];
      const entry = registry[type];
      if (v === null || v === undefined) {
        issues.push({
          code: "value",
          row,
          type,
          message: `Row ${row + 1}: ${type} is empty or not a number.`,
        });
      } else if (entry && (v < entry.min || v > entry.max)) {
        issues.push({
          code: "range",
          row,
          type,
          message: `Row ${row + 1}: ${type} ${v} is outside ${entry.min}..${entry.max} ${entry.unitLabel}.`,
        });
      }
    }
    if (ms(r.end) <= ms(r.start)) {
      issues.push({ code: "period", row, message: `Row ${row + 1} does not end after it starts.` });
    }
    const prev = draft.intervals[row - 1];
    if (prev && ms(r.start) < ms(prev.end)) {
      issues.push({ code: "overlap", row, message: `Row ${row + 1} starts before row ${row} ends.` });
    } else if (prev && ms(r.start) > ms(prev.end) && REPEATING.has(draft.recurrence.kind)) {
      // Receivers shift the whole pattern by (last end - first start): a hole inside
      // it is repeated too, with nothing declared for that time.
      issues.push({
        code: "gap",
        row,
        message: `A repeating series has no price from ${hhmmUtc(prev.end)} to ${hhmmUtc(r.start)}.`,
      });
    }
  });
  return issues;
}

/**
 * The priority a published draft gets so that it wins over the events it
 * replaces. Lower number wins; an absent priority is the lowest of all; at 0 the
 * newer `createdDateTime` breaks the tie (BL-02, `rate_schedule.rs`).
 */
/** The priorities a new event carrying `types` must beat: every event carrying one of them. */
export function replacedPriorities(
  events: { intervals?: unknown; priority?: number | null }[],
  types: string[],
): (number | null | undefined)[] {
  return events
    .filter((e) => eventPayloadTypes(e.intervals).some((t) => types.includes(t)))
    .map((e) => e.priority);
}

export function supersedePriority(replaced: (number | null | undefined)[]): number {
  const numbers = replaced.filter((p): p is number => typeof p === "number");
  return numbers.length === 0 ? 0 : Math.max(0, Math.min(...numbers) - 1);
}

/**
 * The event to publish. The only way this module builds one, so an event goes out
 * with its contract: every payload type is looked up in the registry (an unknown
 * one throws) and its units and currency are written as `payloadDescriptors`.
 */
export function toEventInput(
  draft: SignalDraft,
  registry: SignalRegistry,
  replacedPriorities: (number | null | undefined)[],
): EventInput {
  const entries = draft.types.map((t) => lookupSignal(registry, t));
  const issues = validateDraft(draft, registry);
  if (issues.length > 0) {
    throw new Error(`draft is invalid: ${issues[0].message}`);
  }
  const payloadDescriptors: EventPayloadDescriptor[] = entries.map((e) => ({
    payloadType: e.payloadType,
    units: e.units,
    ...(e.currency ? { currency: e.currency } : {}),
  }));
  return {
    programID: draft.programID,
    eventName: draft.eventName,
    priority: supersedePriority(replacedPriorities),
    duration: durationFromRecurrence(draft.recurrence),
    intervalPeriod: { start: draft.intervals[0].start },
    targets: draft.targets,
    payloadDescriptors,
    intervals: draft.intervals.map((r, id) => ({
      id,
      intervalPeriod: { start: r.start, duration: formatIsoDuration(ms(r.end) - ms(r.start)) },
      payloads: draft.types.map((type) => ({ type, values: [r.values[type]] })),
    })),
  };
}

/**
 * A copy of a stored event to edit and publish as a new event: its series as a draft, moved to the
 * current occurrence (`shiftToNow`), named "Copy of …" so it is not mistaken for the original.
 * `movedFrom` is where the stored pattern began when the copy was moved, else null. The stored
 * event is not touched: publishing creates a new one.
 */
export function copyOfEvent(
  event: SourceEvent,
  pattern: PatternInterval[],
  registry: SignalRegistry,
  nowMs: number,
): { draft: SignalDraft; movedFrom: string | null } {
  const asStored = draftFromPattern(event, pattern, registry);
  const current = shiftToNow(asStored, nowMs);
  const name = asStored.eventName;
  const eventName = name.startsWith("Copy of ") || name === "" ? name : `Copy of ${name}`;
  return {
    draft: { ...current, eventName },
    movedFrom: current === asStored ? null : asStored.intervals[0].start,
  };
}
