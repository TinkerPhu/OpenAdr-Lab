import { useMemo, type ReactElement } from "react";
import { Alert, Typography } from "@mui/material";
import type { TimeSeriesSeriesSpec } from "@lab/ui/TimeSeriesChart";
import { EmptyState } from "@lab/ui/EmptyState";
import { TARIFF_LINE_STYLE } from "@lab/ui/types";
import type { FleetSignals, SignalBand } from "../api/types";
import { tariffGroups, tariffRows } from "../utils/fleetTariff";
import { TARIFF_KIND, type SignalKind } from "../utils/signalKinds";
import { fleetChartWindow } from "./fleetChartWindow";
import { SignalLinesChart, TARIFF_AXIS_ID, TARIFF_CHART_HEIGHT } from "./SignalLinesChart";

export { TARIFF_AXIS_ID };

/** A limit is dashed like a live tariff but stops where its band does, in kW. */
const LIMIT_LINE_STYLE = {
  strokeDasharray: "5 5",
  connectNulls: false,
  formatter: (v: number) => `${v} kW`,
};

/**
 * The live signals of one kind (a tariff, or a site limit) for the largest group of VENs, with an
 * unpublished draft beside it: the signal workbench's chart. The Fleet page, which shows every
 * tariff, uses `FleetTariffGroupsChart`.
 *
 * The workbench edits one series, so this draws one live import/export pair (dashed) and the
 * draft (solid); when VENs are on other ones it says so and points at the Fleet page.
 */
export function FleetSignalChart({
  signals,
  windowMinutes,
  tickMinutes,
  nowMs,
  aheadMinutes = 0,
  draftBands = [],
  overlay,
  kind = TARIFF_KIND,
}: {
  signals?: FleetSignals;
  windowMinutes: number;
  /** Tick spacing, chosen per window by the page so both charts agree. */
  tickMinutes: number;
  nowMs: number;
  /** Minutes past now the axis runs; see `SignalLinesChart`. */
  aheadMinutes?: number;
  /** An unpublished series (the signal workbench's draft), drawn solid beside the live one. */
  draftBands?: SignalBand[];
  /** Painted over the plot (recharts `<Customized>`): the workbench's pointer-editing layer. */
  overlay?: ReactElement;
  /** Which signals: the tariff (default) or the site limits. */
  kind?: SignalKind;
}) {
  const { tMin, tMax } = fleetChartWindow(nowMs, windowMinutes, aheadMinutes);

  const { rows, live, otherGroups, knownVens } = useMemo(() => {
    const { groups, knownVens } = tariffGroups(signals, nowMs, kind);
    const live = groups[0];
    return {
      rows: tariffRows(live?.bands ?? [], tMin, tMax, draftBands, kind),
      live,
      otherGroups: groups.length - 1,
      knownVens,
    };
  }, [signals, nowMs, tMin, tMax, draftBands, kind]);

  const style = kind.holds === "until-next" ? TARIFF_LINE_STYLE : LIMIT_LINE_STYLE;
  const line = (key: string, color: string, solid: boolean): TimeSeriesSeriesSpec => ({
    key,
    axisId: kind.axis.id,
    dataKey: (row) => row.values?.[key] ?? null,
    color,
    // `type` and `strokeWidth` are deliberately unset for the live pair: inheriting
    // TimeSeriesChart's stepAfter/1.5 defaults is what keeps this identical to the VEN
    // Controller tab without restating them here. The draft is solid where the live one is
    // dashed, so the two read apart even where they share a colour and a value.
    ...(solid
      ? { strokeWidth: 2.5, connectNulls: style.connectNulls, formatter: style.formatter }
      : style),
  });
  const series = [
    line(kind.liveKeys[0], kind.colors[0], false),
    line(kind.liveKeys[1], kind.colors[1], false),
    ...(draftBands.length > 0
      ? [line(kind.draftKeys[0], kind.colors[0], true), line(kind.draftKeys[1], kind.colors[1], true)]
      : []),
  ];

  if (rows.length === 0) {
    return (
      <EmptyState
        message={`No ${kind.id} was announced to the fleet in the last ${windowMinutes} minutes.`}
        testId={`fleet-${kind.id}-empty`}
        height={TARIFF_CHART_HEIGHT}
      />
    );
  }

  return (
    <>
      {otherGroups > 0 && (
        <Alert severity="info" data-testid={`fleet-${kind.id}-other-groups`}>
          {otherGroups} other {kind.id}(s) are in force for other VENs. The dashed line is{" "}
          {live.label}; the Fleet page shows all of them.
        </Alert>
      )}
      <SignalLinesChart
        rows={rows}
        series={series}
        windowMinutes={windowMinutes}
        tickMinutes={tickMinutes}
        nowMs={nowMs}
        aheadMinutes={aheadMinutes}
        overlay={overlay}
        axis={kind.axis}
        testId={`fleet-${kind.id}-chart`}
      />
      <Typography variant="caption" color="text.secondary" data-testid={`fleet-${kind.id}-source`}>
        VTN events as of now · {live?.label ?? `no ${kind.id}`} · {knownVens} VENs known
      </Typography>
    </>
  );
}
