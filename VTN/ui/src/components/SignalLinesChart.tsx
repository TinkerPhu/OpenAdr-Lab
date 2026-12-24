import { useMemo, type ReactElement } from "react";
import { TimeSeriesChart } from "@lab/ui/TimeSeriesChart";
import type { TimeSeriesSeriesSpec } from "@lab/ui/TimeSeriesChart";
import { CELL_CHART_HEIGHT } from "@lab/ui/chartLayout";
import { renderDayNightShading } from "@lab/ui/DayNightShading";
import type { TimestampedRow } from "@lab/ui/mergeSeries";
import {
  fleetChartWindow,
  fleetChartTicks,
  FLEET_AXIS_WIDTH,
  FLEET_TICK_INTERVAL,
} from "./fleetChartWindow";
import { LAB_LOCATION } from "../utils/labLocation";
import { TARIFF_AXIS, TARIFF_AXIS_ID, type SignalAxis } from "../utils/signalKinds";

export { TARIFF_AXIS_ID };

/** Twice the standard cell height, as asked for — deliberately the literal 2x
 *  rather than the existing CELL_CHART_HEIGHT_TALL, which is 2.5x. */
export const TARIFF_CHART_HEIGHT = CELL_CHART_HEIGHT * 2;

/**
 * The one signal chart: signal lines over time on the fleet's shared window, ticks, day/night
 * shading and one value axis (the tariff's unless told otherwise). The workbench's live-plus-draft
 * charts (tariff and limits) and the Fleet page's per-group tariff charts differ only in which
 * lines and which axis they hand it.
 */
export function SignalLinesChart({
  rows,
  series,
  windowMinutes,
  tickMinutes,
  nowMs,
  aheadMinutes = 0,
  overlay,
  testId,
  axis = TARIFF_AXIS,
}: {
  rows: TimestampedRow[];
  series: TimeSeriesSeriesSpec[];
  windowMinutes: number;
  /** Tick spacing, chosen per window by the page so both charts agree. */
  tickMinutes: number;
  nowMs: number;
  /** Minutes past now the axis runs. The Fleet page looks back only; the tariff workbench
   *  looks ahead, because the interesting part of a tariff is the part that has not happened. */
  aheadMinutes?: number;
  /** Painted over the plot (recharts `<Customized>`): the workbench's pointer-editing layer. */
  overlay?: ReactElement;
  testId: string;
  /** The value axis; the tariff's by default. */
  axis?: SignalAxis;
}) {
  const { tMin, tMax } = fleetChartWindow(nowMs, windowMinutes, aheadMinutes);
  const ticks = fleetChartTicks(tMin, tMax, tickMinutes);

  // Memoised: one React element plus one DOM rect per band, rebuilt on every
  // render otherwise, and this component re-renders on each poll.
  const dayNight = useMemo(
    () =>
      renderDayNightShading(axis.id, {
        tMin,
        tMax,
        latitudeDeg: LAB_LOCATION.latitudeDeg,
        longitudeDeg: LAB_LOCATION.longitudeDeg,
      }),
    [tMin, tMax, axis.id],
  );
  const values = useMemo(() => rows.flatMap((row) => Object.values(row.values ?? {})), [rows]);

  return (
    <TimeSeriesChart
      data={rows}
      tMin={tMin}
      tMax={tMax}
      axes={[
        {
          id: axis.id,
          unit: axis.unit,
          width: FLEET_AXIS_WIDTH,
          domain: axis.domain(values),
        },
      ]}
      series={series}
      nowMs={nowMs}
      referenceAxisId={axis.id}
      backgroundAreas={dayNight}
      extraReferenceAreas={overlay ? [overlay] : undefined}
      xAxisTicks={ticks}
      xAxisInterval={FLEET_TICK_INTERVAL}
      height={TARIFF_CHART_HEIGHT}
      xAxisTickFormatter={(ts: number) => new Date(ts).toLocaleTimeString()}
      interactiveLegend
      testId={testId}
    />
  );
}
