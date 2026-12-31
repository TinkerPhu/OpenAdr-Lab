import { useMemo } from "react";
import { Alert, Stack, Typography } from "@mui/material";
import type { TimeSeriesSeriesSpec } from "@lab/ui/TimeSeriesChart";
import { EmptyState } from "@lab/ui/EmptyState";
import { TARIFF_LINE_STYLE } from "@lab/ui/types";
import type { FleetSignals } from "../api/types";
import { tariffGroups, tariffLineRows, type TariffGroup } from "../utils/fleetTariff";
import { venColor } from "../utils/venColor";
import { fleetChartWindow } from "./fleetChartWindow";
import {
  ASSUMED_LINE_STYLE,
  loadingSignalMessage,
  noSignalMessage,
  SignalLinesChart,
  TARIFF_AXIS_ID,
  TARIFF_CHART_HEIGHT,
} from "./SignalLinesChart";

/** More lines than this stop being readable; the rest are named in a note. */
export const MAX_TARIFF_GROUPS = 8;

/** A group keeps its colour while its VENs do, across refetches and pages. */
const groupColor = (group: TariffGroup) => venColor(group.vens.join(","));

/**
 * Every tariff the fleet is under, one line each: import above, export below, a group in one
 * colour in both. Each line is labelled with the short name of its event and the number of VENs;
 * hovering the label lists them. Several tariffs are normal here — the lab sends targeted events
 * to test staggering — so a split is shown, never reported as disagreement.
 *
 * What it draws is the VTN's events as they stand now, resolved per VEN by the BFF with the
 * ranking the VEN uses. It does not know what a VEN adopted at a past time.
 *
 * The Fleet page draws it twice: over the past window above the power the fleet drew, and
 * `aheadMinutes` into the future above the plan the fleet made for those prices. Ahead, `assumed`
 * adds what the VENs plan with, from their plans, grouped the same way and dotted: where nothing
 * is announced, that is the price each VEN filled in itself.
 */
export function FleetTariffGroupsChart({
  signals,
  windowMinutes,
  tickMinutes,
  nowMs,
  aheadMinutes = 0,
  assumed,
  loading = false,
}: {
  signals?: FleetSignals;
  /** True while the first answer is still on the way: the chart says so instead of "none". */
  loading?: boolean;
  /** What the VENs plan with (`usePlannedSignals`), drawn dotted beside the announced tariffs. */
  assumed?: FleetSignals;
  /** Minutes before now the chart starts. */
  windowMinutes: number;
  /** Minutes past now it ends; a whole number of hours. */
  aheadMinutes?: number;
  tickMinutes: number;
  nowMs: number;
}) {
  const { tMin, tMax } = fleetChartWindow(nowMs, windowMinutes, aheadMinutes);
  const { drawn, hidden, assumedCount, knownVens, unpricedVens, importRows, exportRows } = useMemo(() => {
    const { groups, knownVens, unpricedVens } = tariffGroups(signals, nowMs);
    const assumedGroups = tariffGroups(assumed, nowMs).groups.map((g) => ({ ...g, assumed: true }));
    const all = [...groups.map((g) => ({ ...g, assumed: false })), ...assumedGroups];
    const drawn = all.slice(0, MAX_TARIFF_GROUPS);
    const lines = (payloadType: string) =>
      drawn.map((g) => ({
        key: g.label,
        bands: g.bands.filter((b) => b.payloadType === payloadType),
      }));
    return {
      drawn,
      hidden: all.slice(MAX_TARIFF_GROUPS),
      assumedCount: assumedGroups.reduce((n, g) => n + g.vens.length, 0),
      knownVens,
      unpricedVens,
      importRows: tariffLineRows(lines("PRICE"), tMin, tMax),
      exportRows: tariffLineRows(lines("EXPORT_PRICE"), tMin, tMax),
    };
  }, [signals, assumed, nowMs, tMin, tMax]);

  if (importRows.length === 0 && exportRows.length === 0) {
    return (
      <EmptyState
        message={loading ? loadingSignalMessage("tariff") : noSignalMessage("tariff", windowMinutes, aheadMinutes)}
        testId={loading ? "fleet-tariff-loading" : "fleet-tariff-empty"}
        height={TARIFF_CHART_HEIGHT}
      />
    );
  }

  const seriesOf = (group: TariffGroup & { assumed: boolean }): TimeSeriesSeriesSpec => ({
    key: group.label,
    axisId: TARIFF_AXIS_ID,
    dataKey: (row) => row.values?.[group.label] ?? null,
    color: groupColor(group),
    ...(group.assumed ? ASSUMED_LINE_STYLE : TARIFF_LINE_STYLE),
  });
  const chart = (rows: typeof importRows, testId: string) => (
    <SignalLinesChart
      rows={rows}
      series={drawn.map(seriesOf)}
      windowMinutes={windowMinutes}
      aheadMinutes={aheadMinutes}
      tickMinutes={tickMinutes}
      nowMs={nowMs}
      testId={testId}
    />
  );

  return (
    <>
      <Typography variant="caption" color="text.secondary">
        Import
      </Typography>
      {chart(importRows, "fleet-tariff-import-chart")}
      <Typography variant="caption" color="text.secondary">
        Export
      </Typography>
      {chart(exportRows, "fleet-tariff-export-chart")}
      {/* The hover is the VEN list: the legend inside the chart cannot carry it. */}
      <Stack direction="row" flexWrap="wrap" gap={1.5} data-testid="fleet-tariff-groups">
        {drawn.map((g) => (
          <Typography
            key={g.key}
            variant="caption"
            title={g.hover}
            data-testid={g.assumed ? "fleet-tariff-assumed-group" : "fleet-tariff-group"}
            sx={{ borderLeft: 4, borderLeftStyle: g.assumed ? "dotted" : "solid", borderColor: groupColor(g), pl: 0.75 }}
          >
            {g.label}
          </Typography>
        ))}
      </Stack>
      {hidden.length > 0 && (
        <Alert severity="info" data-testid="fleet-tariff-more">
          {hidden.length} more tariff(s) not drawn: {hidden.map((g) => g.hover).join("; ")}
        </Alert>
      )}
      <Typography variant="caption" color="text.secondary" data-testid="fleet-tariff-source">
        VTN events as of now, resolved per VEN · {knownVens - unpricedVens.length} of {knownVens}{" "}
        VENs priced
        {assumedCount > 0 && <> · dotted: what {assumedCount} VEN(s) plan with, from their plans</>}
      </Typography>
    </>
  );
}
