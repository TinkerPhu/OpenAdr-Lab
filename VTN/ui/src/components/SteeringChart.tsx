import { useMemo, type ReactElement } from "react";
import { TimeSeriesChart } from "@lab/ui/TimeSeriesChart";
import type { TimeSeriesBandSpec, TimeSeriesSeriesSpec } from "@lab/ui/TimeSeriesChart";
import { EmptyState } from "@lab/ui/EmptyState";
import { minSpanDomain } from "@lab/ui/axisDomain";
import { CELL_CHART_HEIGHT } from "@lab/ui/chartLayout";
import type { TimestampedRow } from "@lab/ui/mergeSeries";
import type { GapRow, PlanHour } from "../api/types";
import { fleetChartTicks, FLEET_AXIS_WIDTH, FLEET_TICK_INTERVAL } from "./fleetChartWindow";
import { FLEET_LIMIT_KEY } from "../utils/fleetTariff";
import { LIMIT_KIND } from "../utils/signalKinds";
import { localTimeTick } from "@lab/ui/localTime";

/** The steering chart's y axis; the target's drag layer reads its scale by this id. */
export const STEERING_AXIS_ID = "steering";
export const PLANNED_KEY = "Planned (net)";
export const TARGET_SERIES_KEY = "Target";
export const LOWEST_KEY = "Lowest reachable";
const PLANNED_COLOR = "#1976d2";
const TARGET_COLOR = "#2e7d32";
const LOWEST_COLOR = "#8d6e63";
const LIMIT_COLOR = LIMIT_KIND.colors[0];

/** The error band around the plan for one hour: ± this many kW, or nothing known. */
export type BandHalfWidth = (row: { start: string }) => number | null;

/** One drawn hour: the plan and the target over it, either of them possibly absent. */
type ChartHour = { start: string; end: string; plannedKw: number | null; targetKw: number | null };

/**
 * The hours the chart draws: every plan hour (the 48 h steering grid) and every target slot, by
 * start. A target slot takes the plan from the plan hour that starts with it; without plan hours
 * (an older BFF, or a test) the target rows carry their own planned value.
 */
function chartHours(rows: GapRow[], planHours: PlanHour[] | undefined): ChartHour[] {
  const byStart = new Map<string, ChartHour>();
  for (const h of planHours ?? []) {
    byStart.set(h.start, { start: h.start, end: h.end, plannedKw: h.plannedKw, targetKw: null });
  }
  for (const r of rows) {
    const plan = byStart.get(r.start);
    byStart.set(r.start, {
      start: r.start,
      end: r.end,
      plannedKw: planHours ? (plan?.plannedKw ?? null) : r.plannedKw,
      targetKw: r.targetKw,
    });
  }
  return [...byStart.values()].sort((a, b) => Date.parse(a.start) - Date.parse(b.start));
}

/**
 * The fleet plan over the steered VENs against the target, hour by hour, both as net power (kW,
 * positive = import). Every value is the BFF's (`GET /api/steering/gap`): the chart draws, it does
 * not compute. With `bandKw` the plan carries its historical error band (`fleet-plan-accuracy`).
 * With `planHours` the plan is drawn over every hour of the steering grid, target or not; with
 * `window` the axis is the cockpit's, shared with the tariff and limit charts above it.
 */
export function SteeringChart({
  rows,
  planHours,
  window,
  nowMs,
  overlay,
  bandKw,
  lowestKw,
  fleetLimitAt,
  tickMinutes = 180,
}: {
  rows: GapRow[];
  /** The plan on the 48 h steering grid (`planHours` of the gap response). */
  planHours?: PlanHour[];
  /** The time axis; absent, it spans the drawn hours. */
  window?: { tMin: number; tMax: number };
  nowMs: number;
  /** The target's drag layer (recharts `<Customized>`). */
  overlay?: ReactElement;
  bandKw?: BandHalfWidth;
  /** The fleet's lowest reachable power per hour start (`fleet-cockpit-limits` D6): how far limits could bring the plan down. */
  lowestKw?: Map<string, number>;
  /** The fleet's import limit at a time (`fleetImportLimitKw` over the steered VENs), read at each hour's middle. */
  fleetLimitAt?: (atMs: number) => number | null;
  tickMinutes?: number;
}) {
  const data = useMemo<TimestampedRow[]>(() => {
    const hours = chartHours(rows, planHours);
    if (hours.length === 0) return [];
    const points = hours.map((r) => {
      const half = bandKw?.(r) ?? null;
      return {
        ts: Date.parse(r.start),
        values: {
          [PLANNED_KEY]: r.plannedKw,
          [TARGET_SERIES_KEY]: r.targetKw,
          [LOWEST_KEY]: lowestKw?.get(r.start) ?? null,
          [FLEET_LIMIT_KEY]: fleetLimitAt?.((Date.parse(r.start) + Date.parse(r.end)) / 2) ?? null,
          lower: r.plannedKw !== null && half !== null ? r.plannedKw - half : null,
          upper: r.plannedKw !== null && half !== null ? r.plannedKw + half : null,
        },
      };
    });
    // A closing row, so the last hour is held across its whole length.
    const last = hours[hours.length - 1];
    return [...points, { ts: Date.parse(last.end), values: { ...points[points.length - 1].values } }];
  }, [rows, planHours, bandKw, lowestKw, fleetLimitAt]);
  const hasLimit = data.some((r) => r.values?.[FLEET_LIMIT_KEY] != null);

  if (data.length === 0) {
    return (
      <EmptyState
        message="No plan and no target yet: start a target from the plan once the VENs have planned."
        testId="steering-chart-empty"
        height={CELL_CHART_HEIGHT}
      />
    );
  }

  const tMin = window?.tMin ?? data[0].ts;
  const tMax = window?.tMax ?? data[data.length - 1].ts;
  const line = (key: string, color: string, dash?: string): TimeSeriesSeriesSpec => ({
    key,
    axisId: STEERING_AXIS_ID,
    dataKey: (row) => row.values?.[key] ?? null,
    color,
    type: "stepAfter",
    strokeWidth: 2,
    ...(dash ? { strokeDasharray: dash } : {}),
    formatter: (v) => `${v.toFixed(1)} kW`,
  });
  const bands: TimeSeriesBandSpec[] = bandKw
    ? [
        {
          key: "Plan error band",
          axisId: STEERING_AXIS_ID,
          lower: (row) => row.values?.lower ?? null,
          upper: (row) => row.values?.upper ?? null,
          color: PLANNED_COLOR,
          fillOpacity: 0.15,
          formatter: (lo, hi) => `${lo.toFixed(1)} – ${hi.toFixed(1)} kW`,
        },
      ]
    : [];
  const values = data.flatMap((r) => Object.values(r.values ?? {}));

  return (
    <TimeSeriesChart
      data={data}
      tMin={tMin}
      tMax={tMax}
      axes={[{ id: STEERING_AXIS_ID, unit: " kW", width: FLEET_AXIS_WIDTH, domain: minSpanDomain(values, 10) }]}
      series={[
        line(PLANNED_KEY, PLANNED_COLOR),
        line(TARGET_SERIES_KEY, TARGET_COLOR, "6 3"),
        ...(lowestKw && lowestKw.size > 0 ? [line(LOWEST_KEY, LOWEST_COLOR, "2 3")] : []),
        ...(hasLimit ? [{ ...line(FLEET_LIMIT_KEY, LIMIT_COLOR), strokeWidth: 3.5, strokeOpacity: 0.45 }] : []),
      ]}
      bands={bands}
      nowMs={nowMs}
      referenceAxisId={STEERING_AXIS_ID}
      extraReferenceAreas={overlay ? [overlay] : undefined}
      xAxisTicks={fleetChartTicks(tMin, tMax, tickMinutes)}
      xAxisInterval={FLEET_TICK_INTERVAL}
      height={CELL_CHART_HEIGHT * 2}
      xAxisTickFormatter={localTimeTick}
      interactiveLegend
      testId="steering-chart"
    />
  );
}
