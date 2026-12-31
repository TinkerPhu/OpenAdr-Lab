/**
 * The signals a fleet plan was made with, as faint lines behind it: the import and export price
 * each group of VENs planned with, and the fleet's import and export limit (the sum of the VENs'
 * effective limits, where every one has one). Read from the plans' own slots
 * (`GET /api/fleet/planned-signals`), so the plan before a publish is drawn with what it was made
 * with, not with what was announced later.
 *
 * VENs that planned with identical prices are one tariff (`tariffGroups`), so a fleet on one
 * tariff draws one pair of price lines and a split fleet draws one pair per group; each group, and
 * each limit, is one entry the operator can switch on and off (`toggle`).
 */
import type { NamedSample, TimestampedRow } from "@lab/ui/mergeSeries";
import { locfFillKeys, mergeTimestampedSeries } from "@lab/ui/mergeSeries";
import type { FleetSignals } from "../api/types";
import { bandLineRows, fleetLimitBands, tariffGroups, tariffLineRows, type TariffLine } from "./fleetTariff";
import { LIMIT_KIND, TARIFF_KIND } from "./signalKinds";

export type PlanSignalLine = {
  /** The series key, unique on the chart. */
  key: string;
  /** What the Signals menu switches: a tariff group or a limit, for both plans at once. */
  toggle: string;
  /** Which axis it is drawn on: the price axis, or the plan's own kW axis (a limit). */
  axis: "price" | "kw";
  color: string;
  /** The plan it belongs to: drawn solid for now, dashed for before. */
  plan: "now" | "before";
};

export type PlanSignals = { lines: PlanSignalLine[]; toggles: { id: string; label: string }[] };

/** A group of VENs in words: up to three names, else the first and the count. */
export function vensLabel(vens: string[]): string {
  if (vens.length <= 3) return vens.join(", ");
  return `${vens[0]}, … (${vens.length} VENs)`;
}

const scoped = (signals: FleetSignals | undefined, vens: string[]): FleetSignals | undefined =>
  signals && vens.length > 0 ? { ...signals, vens: signals.vens.filter((v) => vens.includes(v.venName)) } : signals;

/** The lines of one plan's signals, and the rows they need, over `[tMin, tMax)`. */
function linesOf(
  planned: FleetSignals | undefined,
  vens: string[],
  plan: "now" | "before",
  nowMs: number,
  tMin: number,
  tMax: number,
): { lines: PlanSignalLine[]; toggles: { id: string; label: string }[]; rows: TimestampedRow[] } {
  const signals = scoped(planned, vens);
  const suffix = plan === "before" ? " (before)" : "";
  const lines: PlanSignalLine[] = [];
  const toggles: { id: string; label: string }[] = [];
  const priceLines: TariffLine[] = [];
  const { groups } = tariffGroups(signals, nowMs, TARIFF_KIND);
  for (const g of groups) {
    const label = vensLabel(g.vens);
    const toggle = `tariff:${g.key}`;
    toggles.push({ id: toggle, label: `Tariff of ${label}${suffix}` });
    TARIFF_KIND.types.forEach((type, i) => {
      const key = `${i === 0 ? "Import" : "Export"} price, ${label}${suffix}`;
      priceLines.push({ key, bands: g.bands.filter((b) => b.payloadType === type) });
      lines.push({ key, toggle, axis: "price", color: TARIFF_KIND.colors[i], plan });
    });
  }
  const limitLines: TariffLine[] = LIMIT_KIND.types.map((type, i) => {
    const key = `${i === 0 ? "Import" : "Export"} limit (sum)${suffix}`;
    const toggle = `limit:${type}`;
    toggles.push({ id: toggle, label: `${i === 0 ? "Import" : "Export"} limit (sum)` });
    lines.push({ key, toggle, axis: "kw", color: LIMIT_KIND.colors[i], plan });
    return { key, bands: fleetLimitBands(signals, vens, tMin, tMax, type) };
  });
  return {
    lines,
    toggles,
    rows: [...tariffLineRows(priceLines, tMin, tMax), ...bandLineRows(limitLines, tMin, tMax)],
  };
}

/**
 * The signal lines of the plan now and the plan before, and `rows` with their samples merged in, so
 * every line of the chart reads one row array (recharts resolves a tooltip by row index).
 * Toggles are listed once even when both plans have them.
 */
export function planSignals(
  rows: TimestampedRow[],
  now: FleetSignals | undefined,
  before: FleetSignals | undefined,
  vens: string[],
  nowMs: number,
  tMin: number,
  tMax: number,
): PlanSignals & { rows: TimestampedRow[] } {
  const parts = [linesOf(now, vens, "now", nowMs, tMin, tMax), linesOf(before, vens, "before", nowMs, tMin, tMax)];
  const samples: NamedSample[] = parts.flatMap((p) =>
    p.rows.flatMap((r) =>
      Object.entries(r.values ?? {})
        .filter((e): e is [string, number] => typeof e[1] === "number")
        .map(([key, value]) => ({ ts: r.ts, key, value })),
    ),
  );
  const seen = new Set<string>();
  const toggles = parts
    .flatMap((p) => p.toggles)
    .filter((t) => (seen.has(t.id) ? false : (seen.add(t.id), true)));
  // Only a line with a value somewhere is offered; a limit no VEN set is no line.
  const drawn = new Set(samples.map((s) => s.key));
  const lines = parts.flatMap((p) => p.lines).filter((l) => drawn.has(l.key));
  const offered = new Set(lines.map((l) => l.toggle));
  return {
    lines,
    toggles: toggles.filter((t) => offered.has(t.id)),
    // A price holds until the next one, so a hover between two price steps still shows it.
    rows: locfFillKeys(
      mergeTimestampedSeries(rows, samples),
      lines.filter((l) => l.axis === "price").map((l) => l.key),
    ),
  };
}
