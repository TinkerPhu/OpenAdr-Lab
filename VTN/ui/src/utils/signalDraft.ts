/**
 * The Steering editor's draft: the one state every input mode edits (the chart's handles, the
 * rows, a paste, Enter over a selection), so there is no second state to keep in step. A draft is
 * a pattern of intervals, never an expansion, plus how it repeats; the editor's drafts are 24 h
 * patterns from now (`dayPattern`). Every function here is pure and returns a new draft.
 *
 * What this module deliberately does not know:
 *   - what a signal's unit is or what range is sane: it takes a `SignalRegistryEntry` for each
 *     type it carries;
 *   - how a recurrence unfolds: the BFF's preview does that with the rule the VEN plans against.
 */
import type { EventInput, EventPayloadDescriptor } from "../api/types";
import {
  durationFromRecurrence,
  formatIsoDuration,
  type Recurrence,
} from "./recurrence";
import { lookupSignal, type SignalRegistry } from "./signalRegistry";
import { localHhmm } from "@lab/ui/localTime";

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

/** Replaces `type` on each of `rows` by `f` of its old value: the one way a selection is edited. */
export function mapRows<S extends EditableSeries>(
  draft: S,
  type: string,
  rows: number[],
  f: (old: number | null) => number | null,
): S {
  const set = new Set(rows);
  return {
    ...draft,
    intervals: draft.intervals.map((r, i) =>
      set.has(i) ? { ...r, values: { ...r.values, [type]: f(r.values[type]) } } : r,
    ),
  };
}

/** Sets `type` to `value` on each of `rows`: Enter on a selection of cells. */
export function fillRows<S extends EditableSeries>(
  draft: S,
  type: string,
  rows: number[],
  value: number | null,
): S {
  return mapRows(draft, type, rows, () => value);
}

function parseCell(token: string): number | null {
  const t = token.trim();
  if (t === "") return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}

/**
 * Pastes spreadsheet text at (`startRow`, the `startTypeIndex`-th signal), laid out the way the
 * editor shows it: intervals left to right, one signal per line.
 *
 * Tokens split on a tab, else a comma or semicolon (so a CSV and a spreadsheet selection both
 * work; a decimal comma is not supported, since it cannot be told from a separator). A copied
 * column (one number per line, more lines than signals from `startTypeIndex` on) runs along the
 * intervals instead. What runs past the last interval is dropped: the pattern is one day long. A
 * token that is not a number becomes an empty cell, which validation then names.
 */
export function pasteRows<S extends EditableSeries>(
  draft: S,
  startRow: number,
  startTypeIndex: number,
  text: string,
): S {
  const lines = text.split(/\r?\n/);
  while (lines.length > 0 && lines[lines.length - 1].trim() === "") lines.pop();
  const split = (line: string) => line.split(line.includes("\t") ? "\t" : /[,;]/);
  let grid = lines.map(split);
  const isColumn = grid.length > draft.types.length - startTypeIndex && grid.every((t) => t.length === 1);
  if (isColumn) grid = [grid.map((t) => t[0])];

  const intervals = draft.intervals.map((r) => ({ ...r, values: { ...r.values } }));
  grid.forEach((tokens, line) => {
    const type = draft.types[startTypeIndex + line];
    if (type === undefined) return;
    tokens.forEach((token, n) => {
      const row = intervals[startRow + n];
      if (row) row.values[type] = parseCell(token);
    });
  });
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
        message: `A repeating series has no price from ${localHhmm(prev.end)} to ${localHhmm(r.start)}.`,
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
