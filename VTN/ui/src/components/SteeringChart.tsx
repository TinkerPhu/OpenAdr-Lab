import { useMemo, type ReactElement } from "react";
import { TimeSeriesChart } from "@lab/ui/TimeSeriesChart";
import type { TimeSeriesBandSpec, TimeSeriesSeriesSpec } from "@lab/ui/TimeSeriesChart";
import { EmptyState } from "@lab/ui/EmptyState";
import { minSpanDomain } from "@lab/ui/axisDomain";
import { CELL_CHART_HEIGHT } from "@lab/ui/chartLayout";
import type { TimestampedRow } from "@lab/ui/mergeSeries";
import type { GapRow } from "../api/types";
import { fleetChartTicks, FLEET_AXIS_WIDTH, FLEET_TICK_INTERVAL } from "./fleetChartWindow";

/** The steering chart's y axis; the target's drag layer reads its scale by this id. */
export const STEERING_AXIS_ID = "steering";
export const PLANNED_KEY = "Planned (net)";
export const TARGET_SERIES_KEY = "Target";
const PLANNED_COLOR = "#1976d2";
const TARGET_COLOR = "#2e7d32";

/** The error band around the plan for one row: ± this many kW, or nothing known. */
export type BandHalfWidth = (row: GapRow) => number | null;

/**
 * The fleet plan over the steered VENs against the target, hour by hour, both as net power (kW,
 * positive = import). Every value is the BFF's (`GET /api/steering/gap`): the chart draws, it does
 * not compute. With `bandKw` the plan carries its historical error band (`fleet-plan-accuracy`).
 */
export function SteeringChart({
  rows,
  nowMs,
  overlay,
  bandKw,
  tickMinutes = 180,
}: {
  rows: GapRow[];
  nowMs: number;
  /** The target's drag layer (recharts `<Customized>`). */
  overlay?: ReactElement;
  bandKw?: BandHalfWidth;
  tickMinutes?: number;
}) {
  const data = useMemo<TimestampedRow[]>(() => {
    if (rows.length === 0) return [];
    const points = rows.map((r) => {
      const half = bandKw?.(r) ?? null;
      return {
        ts: Date.parse(r.start),
        values: {
          [PLANNED_KEY]: r.plannedKw,
          [TARGET_SERIES_KEY]: r.targetKw,
          lower: r.plannedKw !== null && half !== null ? r.plannedKw - half : null,
          upper: r.plannedKw !== null && half !== null ? r.plannedKw + half : null,
        },
      };
    });
    // A closing row, so the last hour is held across its whole length.
    const last = rows[rows.length - 1];
    return [...points, { ts: Date.parse(last.end), values: { ...points[points.length - 1].values } }];
  }, [rows, bandKw]);

  if (data.length === 0) {
    return (
      <EmptyState
        message="No target yet: start one from the plan."
        testId="steering-chart-empty"
        height={CELL_CHART_HEIGHT}
      />
    );
  }

  const tMin = data[0].ts;
  const tMax = data[data.length - 1].ts;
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
      series={[line(PLANNED_KEY, PLANNED_COLOR), line(TARGET_SERIES_KEY, TARGET_COLOR, "6 3")]}
      bands={bands}
      nowMs={nowMs}
      referenceAxisId={STEERING_AXIS_ID}
      extraReferenceAreas={overlay ? [overlay] : undefined}
      xAxisTicks={fleetChartTicks(tMin, tMax, tickMinutes)}
      xAxisInterval={FLEET_TICK_INTERVAL}
      height={CELL_CHART_HEIGHT * 2}
      xAxisTickFormatter={(ts: number) => new Date(ts).toLocaleTimeString()}
      interactiveLegend
      testId="steering-chart"
    />
  );
}
