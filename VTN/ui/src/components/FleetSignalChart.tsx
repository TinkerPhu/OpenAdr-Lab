import { useMemo, type ReactElement } from "react";
import { Typography } from "@mui/material";
import type { CursorKeys, TimeSeriesSeriesSpec } from "@lab/ui/TimeSeriesChart";
import { EmptyState } from "@lab/ui/EmptyState";
import { TARIFF_LINE_STYLE } from "@lab/ui/types";
import type { FleetSignals, SignalBand } from "../api/types";
import { fleetLimitBands, FLEET_LIMIT_KEY, tariffGroups, tariffRows } from "../utils/fleetTariff";
import { TARIFF_KIND, type SignalKind } from "../utils/signalKinds";
import { fleetChartWindow } from "./fleetChartWindow";
import {
  ASSUMED_LINE_STYLE,
  loadingSignalMessage,
  noSignalMessage,
  SignalLinesChart,
  TARIFF_AXIS_ID,
  TARIFF_CHART_HEIGHT,
} from "./SignalLinesChart";
import { localStamp } from "@lab/ui/localTime";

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
 * draft (solid); when VENs are on other ones it says so and points at the Fleet page. For a kind
 * with assumed keys (the tariff), `assumed` adds what the largest group of VENs plans with, dotted:
 * where nothing is announced, that is the price a VEN filled in itself.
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
  assumed,
  loading = false,
  envelopeVens,
  highlights,
  onCursorRange,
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
  /** What the VENs plan with, from their plans (`usePlannedSignals`); read only for a tariff. */
  assumed?: FleetSignals;
  /** True while the first answer is still on the way: the chart says so instead of "none". */
  loading?: boolean;
  /**
   * For the limits: draw the fleet envelope of these VENs (empty: every VEN), the sum of their
   * import limits where every one has one (`fleetLimitBands`).
   */
  envelopeVens?: string[];
  /** Selected time, shaded behind the lines. */
  highlights?: { from: number; to: number }[];
  /** A click or drag on the plot, to select time. */
  onCursorRange?: (fromMs: number, toMs: number, keys: CursorKeys) => void;
}) {
  const { tMin, tMax } = fleetChartWindow(nowMs, windowMinutes, aheadMinutes);

  const { rows, live, assumedGroup, otherGroups, knownVens, envelope } = useMemo(() => {
    const { groups, knownVens } = tariffGroups(signals, nowMs, kind);
    const envelope =
      envelopeVens && kind.holds === "within-band" ? fleetLimitBands(signals, envelopeVens, tMin, tMax) : [];
    const live = groups[0];
    const assumedGroup = kind.assumedKeys
      ? tariffGroups(assumed, nowMs, kind).groups[0]
      : undefined;
    return {
      rows: tariffRows(
        live?.bands ?? [],
        tMin,
        tMax,
        draftBands,
        kind,
        assumedGroup?.bands ?? [],
        envelope.length > 0 ? [{ key: FLEET_LIMIT_KEY, bands: envelope }] : [],
      ),
      live,
      assumedGroup,
      otherGroups: groups.length - 1,
      knownVens,
      envelope,
    };
  }, [signals, assumed, nowMs, tMin, tMax, draftBands, kind, envelopeVens]);

  const style =
    kind.holds === "until-next" ? TARIFF_LINE_STYLE : LIMIT_LINE_STYLE;
  const line = (
    key: string,
    color: string,
    solid: boolean,
  ): TimeSeriesSeriesSpec => ({
    key,
    axisId: kind.axis.id,
    dataKey: (row) => row.values?.[key] ?? null,
    color,
    // `type` and `strokeWidth` are deliberately unset for the live pair: inheriting
    // TimeSeriesChart's stepAfter/1.5 defaults is what keeps this identical to the VEN
    // Controller tab without restating them here. The draft is solid where the live one is
    // dashed, so the two read apart even where they share a colour and a value.
    ...(solid
      ? {
          strokeWidth: 2.5,
          connectNulls: style.connectNulls,
          formatter: style.formatter,
        }
      : style),
  });
  const series = [
    line(kind.liveKeys[0], kind.colors[0], false),
    line(kind.liveKeys[1], kind.colors[1], false),
    ...(draftBands.length > 0
      ? [
          line(kind.draftKeys[0], kind.colors[0], true),
          line(kind.draftKeys[1], kind.colors[1], true),
        ]
      : []),
    ...(kind.assumedKeys && assumedGroup
      ? kind.assumedKeys.map((key, i): TimeSeriesSeriesSpec => ({
          key,
          axisId: kind.axis.id,
          dataKey: (row) => row.values?.[key] ?? null,
          color: kind.colors[i],
          ...ASSUMED_LINE_STYLE,
        }))
      : []),
    ...(envelope.length > 0
      ? [{ ...line(FLEET_LIMIT_KEY, kind.colors[0], true), strokeWidth: 3.5, strokeOpacity: 0.45 }]
      : []),
  ];

  const ended = (signals?.repetitionsEnded ?? []).filter((r) =>
    r.payloadTypes.some((t) => kind.types.includes(t)),
  );
  const endedNotes = ended.map((r) => (
    <Typography
      variant="caption"
      color="warning.main"
      component="div"
      key={r.eventID}
      data-testid={`fleet-${kind.id}-repetition-ended`}
    >
      “{r.eventName ?? r.eventID}” stopped repeating on {localStamp(r.endedAt)}: receivers unroll a
      repeating event for at most 2000 intervals from its first one. Since then the VENs plan with the{" "}
      {kind.id} they assume{kind.assumedKeys ? " (dotted)" : ""}.
    </Typography>
  ));
  if (rows.length === 0) {
    return (
      <>
        {endedNotes}
        <EmptyState
          message={
            loading
              ? loadingSignalMessage(kind.id)
              : noSignalMessage(kind.id, windowMinutes, aheadMinutes)
          }
          testId={
            loading ? `fleet-${kind.id}-loading` : `fleet-${kind.id}-empty`
          }
          height={TARIFF_CHART_HEIGHT}
        />
      </>
    );
  }

  return (
    <>
      {endedNotes}
      {otherGroups > 0 && (
        <Typography variant="caption" color="text.secondary" component="div" data-testid={`fleet-${kind.id}-other-groups`}>
          {otherGroups} other {kind.id}(s) are in force for other VENs. The dashed line is {live.label};
          Load current… lists all of them.
        </Typography>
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
        highlights={highlights}
        onCursorRange={onCursorRange}
      />
      <Typography
        variant="caption"
        color="text.secondary"
        data-testid={`fleet-${kind.id}-source`}
      >
        VTN events as of now · {live?.label ?? `no ${kind.id} announced`} ·{" "}
        {envelope.length > 0 && (
          <span data-testid={`fleet-${kind.id}-envelope`}>
            wide line: the fleet&apos;s import limit, the sum of{" "}
            {envelopeVens?.length ? `the ${envelopeVens.length} chosen VENs'` : "every VEN's"} limits ·{" "}
          </span>
        )}
        {knownVens} VENs known
        {assumedGroup && (
          <>
            {" "}
            · dotted: what {assumedGroup.vens.length} VEN(s) plan with, from
            their plans
          </>
        )}
      </Typography>
    </>
  );
}
