/**
 * The two kinds of signal the workbench drafts and charts, declared once as data: a tariff (import
 * and export price) and a site limit (import and export capacity limit).
 *
 * A kind says which payload types it is made of, what its lines are called and coloured, which
 * axis it is drawn on, and how a value holds between announcements. The chart, the VEN grouping
 * and the row builder read a kind and never branch on which one it is.
 */
import { minSpanDomain, tightSpanDomain, MIN_TARIFF_SPAN_EUR_KWH } from "@lab/ui/axisDomain";
import { COLOR_EXPORT_TARIFF, COLOR_IMPORT_TARIFF } from "@lab/ui/types";

/** The colour of each payload type wherever a signal is drawn by its type (the Signals page). */
export const SIGNAL_TYPE_COLORS: Record<string, string> = {
  IMPORT_CAPACITY_LIMIT: "#c62828",
  EXPORT_CAPACITY_LIMIT: "#ad1457",
  PRICE: "#1565c0",
  EXPORT_PRICE: "#0277bd",
  GHG: "#2e7d32",
  SIMPLE: "#ef6c00",
  ALERT_GRID_EMERGENCY: "#b71c1c",
  DISPATCH_SETPOINT: "#4527a0",
};
const SIGNAL_TYPE_FALLBACK = "#546e7a";

/** One colour per payload type, so a PRICE band never reads as a limit. */
export const colorForSignalType = (t: string) => SIGNAL_TYPE_COLORS[t] ?? SIGNAL_TYPE_FALLBACK;

/** The y axis a signal chart draws against: its id (what an overlay reads), unit and domain. */
export interface SignalAxis {
  id: string;
  unit: string;
  domain: (values: Array<number | null | undefined>) => [number, number];
}

/** The tariff y axis id; an overlay (the workbench's drag layer) reads its scale by it. */
export const TARIFF_AXIS_ID = "tariff";

/**
 * The tariff axis. tightSpanDomain, never minSpanDomain: a tariff is strictly positive with no
 * meaningful zero, and anchoring the axis at 0 squashes a 0.20–0.40 band into the top of the
 * chart. No autoScale either: every line is the same quantity on one axis, so there is no
 * outlier for a toggle to reveal.
 */
export const TARIFF_AXIS: SignalAxis = {
  id: TARIFF_AXIS_ID,
  unit: " €/kWh",
  domain: (values) => tightSpanDomain(values, MIN_TARIFF_SPAN_EUR_KWH),
};

/** The limit axis, anchored at 0: "nothing allowed" is a real value of a limit. */
export const LIMIT_AXIS: SignalAxis = {
  id: "limit",
  unit: " kW",
  domain: (values) => minSpanDomain(values, 10),
};

export interface SignalKind {
  /** Test ids and wording: `fleet-${id}-chart`, "no tariff was announced". */
  id: "tariff" | "limit";
  /** The workbench chart card's heading. */
  workbenchTitle: string;
  /** The import and export payload types, in that order. */
  types: readonly [string, string];
  /** Legend labels of the live pair, then of the draft pair. */
  liveKeys: readonly [string, string];
  draftKeys: readonly [string, string];
  /**
   * Legend labels of what the VENs assume where nothing is announced, read from their plans
   * (`/api/fleet/planned-signals`). Only a tariff has one: a VEN plans every slot at some price,
   * but a slot without a limit has no limit.
   */
  assumedKeys?: readonly [string, string];
  colors: readonly [string, string];
  axis: SignalAxis;
  /**
   * How a value holds between announcements. `until-next`: a price stands until the next one is
   * published, so a line carries forward. `within-band`: a limit ends with its interval, so a
   * line stops there.
   */
  holds: "until-next" | "within-band";
  /** The value steps the editor offers, finest last; the first is the default. */
  stepChoices: readonly number[];
}

export const TARIFF_KIND: SignalKind = {
  id: "tariff",
  workbenchTitle: "Tariff and fleet response",
  types: ["PRICE", "EXPORT_PRICE"],
  liveKeys: ["Import tariff", "Export tariff"],
  draftKeys: ["Import tariff (draft)", "Export tariff (draft)"],
  assumedKeys: ["Import tariff (assumed)", "Export tariff (assumed)"],
  colors: [COLOR_IMPORT_TARIFF, COLOR_EXPORT_TARIFF],
  axis: TARIFF_AXIS,
  holds: "until-next",
  stepChoices: [0.01, 0.001],
};

export const LIMIT_KIND: SignalKind = {
  id: "limit",
  workbenchTitle: "Site limits and fleet response",
  types: ["IMPORT_CAPACITY_LIMIT", "EXPORT_CAPACITY_LIMIT"],
  liveKeys: ["Import limit", "Export limit"],
  draftKeys: ["Import limit (draft)", "Export limit (draft)"],
  colors: [colorForSignalType("IMPORT_CAPACITY_LIMIT"), colorForSignalType("EXPORT_CAPACITY_LIMIT")],
  axis: LIMIT_AXIS,
  holds: "within-band",
  stepChoices: [1, 0.1],
};
