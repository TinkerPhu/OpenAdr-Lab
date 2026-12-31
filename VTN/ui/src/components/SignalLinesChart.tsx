import { useMemo, type ReactElement } from "react";
import { TimeSeriesChart } from "@lab/ui/TimeSeriesChart";
import type { CursorKeys, TimeSeriesSeriesSpec } from "@lab/ui/TimeSeriesChart";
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
import { localTimeTick } from "@lab/ui/localTime";
import { selectionShading } from "./selectionShading";

export { TARIFF_AXIS_ID };

/**
 * What the VENs assume where nothing is announced (from their plans): dotted, so it reads apart
 * from the dashed announced tariff and the solid draft, in the colour of the line it stands beside.
 */
export const ASSUMED_LINE_STYLE = {
  strokeDasharray: "1 4",
  strokeWidth: 2,
  connectNulls: true,
  formatter: (v: number) => `${v} €/kWh`,
};

/**
 * What an empty signal chart says, by the window it draws: the past, the time ahead, or both.
 * `what` is the signal's word ("tariff", "limit").
 */
export function noSignalMessage(what: string, windowMinutes: number, aheadMinutes: number): string {
  const ahead = `for the next ${aheadMinutes / 60} hours`;
  const past = `in the last ${windowMinutes} minutes`;
  if (aheadMinutes > 0 && windowMinutes > 0) return `No ${what} was announced to the fleet ${past} or ${ahead}.`;
  if (aheadMinutes > 0) return `No ${what} is announced to the fleet ${ahead}.`;
  return `No ${what} was announced to the fleet ${past}.`;
}

/**
 * What a signal chart says while its first answer is still on the way: the fleet's signals are
 * read from the VTN and the VENs' plans, which can take seconds, and "none announced" before the
 * answer arrives would claim something nobody knows yet.
 */
export function loadingSignalMessage(what: string): string {
  return `Reading the ${what}s announced to the fleet and planned by the VENs…`;
}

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
  highlights = [],
  onCursorRange,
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
  /** Selected time, shaded behind the lines (the Steering page's time slices). */
  highlights?: { from: number; to: number }[];
  /** A click or drag on the plot, to select time (see `TimeSeriesChart`). */
  onCursorRange?: (fromMs: number, toMs: number, keys: CursorKeys) => void;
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
      backgroundAreas={[...dayNight, ...selectionShading(axis.id, highlights)]}
      onCursorRange={onCursorRange}
      extraReferenceAreas={overlay ? [overlay] : undefined}
      xAxisTicks={ticks}
      xAxisInterval={FLEET_TICK_INTERVAL}
      height={TARIFF_CHART_HEIGHT}
      xAxisTickFormatter={localTimeTick}
      interactiveLegend
      testId={testId}
    />
  );
}
