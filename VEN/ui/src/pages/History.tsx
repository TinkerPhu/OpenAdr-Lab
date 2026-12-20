import { useMemo, useState } from "react";
import {
  Box, Button, Paper, Stack, Table, TableBody, TableCell, TableContainer, TableHead, TableRow, TextField,
  Typography,
} from "@mui/material";
import {
  useHistoryTicks, useHistoryGrid, useHistoryEvents, useHistoryReports, useHistoryForecastAccuracy,
  useSim,
} from "../api/hooks";
import { dayRangeIso, last24hRangeIso } from "../utils/dayRange";
import { useFrozenServerNowMs } from "../utils/useFrozenServerNowMs";
import { AssetTimelineChart } from "../components/controller/charts/AssetTimelineChart";
import { TariffEnvelopeChart } from "../components/controller/charts/TariffEnvelopeChart";
import { GridRatesChart } from "../components/controller/charts/GridRatesChart";
import { SiteHeadroomChart } from "../components/controller/charts/SiteHeadroomChart";
import { assetColor, assetLabel } from "../components/controller/assetDisplay";
import { assetChartSpec } from "../components/controller/assetChartSpecs";
import { assetTypeOf } from "../api/assets";
import type { AssetTimelinePoint, TariffTimePoint } from "../components/controller/types";
import type { ForecastAccuracyRow, SiteHeadroomSample } from "../api/types";

/** History rows are one-minute means (`history_sampling.rs`). Rows further apart than this
 * mean the VEN was not sampling — a shading must not paint a state across that hole. */
const HISTORY_MAX_GAP_MS = 5 * 60_000;

/** Rows per page for the "Events received"/"Reports sent" tables — both can hold far more
 * rows than a [from, to) window alone bounds (e.g. many active events on a short
 * `report_interval_s`), so both are paginated the same way. */
const HISTORY_TABLE_PAGE_SIZE = 50;

/** Shared "X-Y of total" + prev/next footer for a paginated history table — one definition
 * so "Events received" and "Reports sent" (the same row-shape-of-problem) can't drift. */
function HistoryTablePager({
  testIdPrefix, total, limit, offset, onOffsetChange,
}: {
  testIdPrefix: string; total: number; limit: number; offset: number;
  onOffsetChange: (next: number) => void;
}) {
  // A single page needs no controls or count — only show once there's a second page.
  if (total <= limit) return null;
  const from = offset + 1;
  const to = Math.min(offset + limit, total);
  return (
    <Stack direction="row" spacing={1} alignItems="center" sx={{ mt: 1, mb: 2 }}>
      <Button
        size="small" variant="outlined" disabled={offset === 0}
        onClick={() => onOffsetChange(Math.max(0, offset - limit))}
        data-testid={`${testIdPrefix}-prev`}
      >
        Prev
      </Button>
      <Button
        size="small" variant="outlined" disabled={to >= total}
        onClick={() => onOffsetChange(offset + limit)}
        data-testid={`${testIdPrefix}-next`}
      >
        Next
      </Button>
      <Typography variant="body2" color="text.secondary" data-testid={`${testIdPrefix}-summary`}>
        {from}-{to} of {total}
      </Typography>
    </Stack>
  );
}

/** One paginated "time, type, event" table: "Events received" and "Reports sent" are the same
 * shape, so one definition keeps their columns, test ids and pager from drifting apart. */
function HistoryLogTable({
  title, kind, rowTestIdPrefix, rows, total, offset, onOffsetChange,
}: {
  title: string;
  kind: "events" | "reports";
  rowTestIdPrefix: string;
  rows: { at: number; type: string; eventId: string }[];
  total: number;
  offset: number;
  onOffsetChange: (next: number) => void;
}) {
  return (
    <>
      <Typography variant="h6" sx={{ mt: 3 }}>{title}</Typography>
      <TableContainer component={Paper}>
        <Table size="small" data-testid={`history-${kind}-table`}>
          <TableHead>
            <TableRow>
              <TableCell>Time</TableCell>
              <TableCell>Type</TableCell>
              <TableCell>Event ID</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {rows.map((row) => (
              <TableRow key={`${row.eventId}-${row.at}`} data-testid={`${rowTestIdPrefix}-${row.eventId}`}>
                <TableCell>{new Date(row.at).toLocaleString()}</TableCell>
                <TableCell>{row.type}</TableCell>
                <TableCell>{row.eventId}</TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </TableContainer>
      <HistoryTablePager
        testIdPrefix={`history-${kind}-pager`}
        total={total}
        limit={HISTORY_TABLE_PAGE_SIZE}
        offset={offset}
        onOffsetChange={onOffsetChange}
      />
    </>
  );
}

export function HistoryPage() {
  // null = default rolling last-24h window; a "YYYY-MM-DD" string once the user picks a
  // specific UTC calendar day to inspect instead.
  const [date, setDate] = useState<string | null>(null);
  const serverNowMs = useFrozenServerNowMs();
  const { fromIso, toIso } = useMemo(
    () => (date ? dayRangeIso(date) : last24hRangeIso(serverNowMs)),
    [date, serverNowMs]
  );
  const toMs = useMemo(() => new Date(toIso).getTime(), [toIso]);
  // Rolling 24h mode has no single "the" date (it spans two UTC calendar days) — show the
  // newest displayed day so the field is never blank, without treating that as a selection.
  const displayDate = date ?? toIso.slice(0, 10);

  // Paged independently of each other; reset to page 1 whenever the date/range changes,
  // since an offset from a previous window is meaningless against a new one. Adjusted during
  // render (React's documented pattern for resetting state on a prop change) rather than in a
  // useEffect, which would cause an extra commit/cascading render for the same outcome.
  const [eventsOffset, setEventsOffset] = useState(0);
  const [reportsOffset, setReportsOffset] = useState(0);
  const [pagedRangeIso, setPagedRangeIso] = useState({ fromIso, toIso });
  if (pagedRangeIso.fromIso !== fromIso || pagedRangeIso.toIso !== toIso) {
    setPagedRangeIso({ fromIso, toIso });
    setEventsOffset(0);
    setReportsOffset(0);
  }

  const ticksQuery = useHistoryTicks(fromIso, toIso);
  const gridQuery = useHistoryGrid(fromIso, toIso);
  const eventsQuery = useHistoryEvents(fromIso, toIso, HISTORY_TABLE_PAGE_SIZE, eventsOffset);
  const reportsQuery = useHistoryReports(fromIso, toIso, HISTORY_TABLE_PAGE_SIZE, reportsOffset);
  // Rules of hooks — fixed set, so called unconditionally rather than in the render loop below.
  // forecast-accuracy-tracking: every asset's near/far samples in one query, grouped by asset
  // below (W6) — the VEN records them for each forecast asset, whatever its id.
  const forecastQuery = useHistoryForecastAccuracy(fromIso, toIso);
  // Each asset's type picks its chart's state line and shadings (an asset no longer in the
  // roster falls back to its id, which is its type on a default profile).
  const { data: sim } = useSim();

  const { data: ticks = [] } = ticksQuery;
  const { data: grid = [] } = gridQuery;
  const { data: eventsPage = { rows: [], total: 0 } } = eventsQuery;
  const { data: reportsPage = { rows: [], total: 0 } } = reportsQuery;
  const events = eventsPage.rows;
  const reports = reportsPage.rows;
  const { data: forecastRows = [] } = forecastQuery;
  const forecastByAsset: Record<string, ForecastAccuracyRow[]> = {};
  for (const row of forecastRows) (forecastByAsset[row.asset_id] ??= []).push(row);

  // The query keys are derived from `date`, so react-query already refetches whenever the
  // date actually changes. This covers the cases where the user wants a refresh without a
  // key change: reopening the date picker (stale last-24h view, same day re-confirmed) and
  // re-clicking "Last 24h" while already in that mode (the rolling window has drifted).
  const refetchAll = () => {
    // A stale page offset from the previous view could be past the end of a freshly
    // refetched window (fromIso/toIso didn't change identity here, so the effect above
    // won't fire) — reset both tables back to page 1 alongside the refetch.
    setEventsOffset(0);
    setReportsOffset(0);
    ticksQuery.refetch();
    gridQuery.refetch();
    eventsQuery.refetch();
    reportsQuery.refetch();
    forecastQuery.refetch();
  };

  // Clicking the date control means "show this day" even if the displayed value doesn't
  // change (native date inputs only fire onChange on a genuine value change, e.g. re-picking
  // today while the rolling last-24h view is showing the same date). Treat the click as if
  // `displayDate` had just been selected: switch out of rolling mode into the fixed calendar
  // day it's showing, and force a refetch only when that's a no-op (already on that exact day).
  const handleDateControlClick = () => {
    const alreadyOnThisDay = date === displayDate;
    setDate(displayDate);
    if (alreadyOnThisDay) refetchAll();
  };

  const ticksByAsset = useMemo(() => {
    const map = new Map<string, AssetTimelinePoint[]>();
    for (const row of ticks) {
      const points = map.get(row.asset_id) ?? [];
      points.push({
        ts: row.ts,
        values: {
          power_kw: row.power_kw,
          ...(row.soc_pct !== null ? { soc: row.soc_pct / 100 } : {}),
          ...(row.temperature_c !== null ? { temp_c: row.temperature_c } : {}),
          // `!= null`, not `!== null`: a VEN that predates the column omits the key.
          ...(row.plugged != null ? { plugged: row.plugged } : {}),
          ...(row.generation_limit_kw != null ? { generation_limit_kw: row.generation_limit_kw } : {}),
          ...(row.curtailment_source != null ? { curtailment_source: row.curtailment_source } : {}),
        },
      });
      map.set(row.asset_id, points);
    }
    return map;
  }, [ticks]);

  const tariffPoints: TariffTimePoint[] = useMemo(
    () =>
      grid.map((row) => ({
        ts: row.ts,
        importPriceEurKwh: row.import_tariff_eur_kwh,
        exportPriceEurKwh: row.export_tariff_eur_kwh,
        co2GKwh: row.co2_g_kwh,
        totalCostRateEurH:
          row.import_tariff_eur_kwh !== null
            ? row.import_kw * row.import_tariff_eur_kwh -
              row.export_kw * (row.export_tariff_eur_kwh ?? 0)
            : null,
        totalCo2RateGH: row.co2_g_kwh !== null ? row.import_kw * row.co2_g_kwh : null,
        gridPowerKw: row.import_kw - row.export_kw,
        importLimitKw: row.import_limit_kw,
        exportLimitKw: row.export_limit_kw,
        importAllowanceKw: null,
        exportAllowanceKw: null,
      })),
    [grid]
  );

  // Site-headroom-forecast Piece 3/4: persisted mean up_kw/down_kw, null before that
  // migration landed — filtered out rather than plotted as a fake zero band.
  const gridPowerTimeline: AssetTimelinePoint[] = useMemo(
    () => grid.map((row) => ({ ts: row.ts, values: { power_kw: row.import_kw - row.export_kw } })),
    [grid]
  );
  const headroomHistory: SiteHeadroomSample[] = useMemo(
    () =>
      grid
        .filter((row) => row.up_kw !== null && row.down_kw !== null)
        .map((row) => ({
          ts: new Date(row.ts).toISOString(),
          up_kw: row.up_kw as number,
          down_kw: row.down_kw as number,
        })),
    [grid]
  );

  return (
    <Box sx={{ p: 2 }} data-testid="history-page">
      <Typography variant="h5" gutterBottom>History</Typography>
      <Stack direction="row" spacing={1} alignItems="center" sx={{ mb: 1 }}>
        <TextField
          label="Date (UTC)"
          type="date"
          size="small"
          value={displayDate}
          onChange={(e) => setDate(e.target.value || null)}
          inputProps={{ "data-testid": "history-date-input", onClick: handleDateControlClick }}
          InputLabelProps={{ shrink: true }}
        />
        <Button
          variant="outlined"
          onClick={() => {
            const alreadyOnLast24h = date === null;
            setDate(null);
            if (alreadyOnLast24h) refetchAll();
          }}
          data-testid="history-last-24h-btn"
          sx={{ height: 40 }}
        >
          Last 24h
        </Button>
      </Stack>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
        {date ? `Showing ${date} (UTC)` : "Showing the last 24 hours — pick a date above to view a specific UTC day"}
      </Typography>

      <Typography variant="h6">Grid</Typography>
      <TariffEnvelopeChart
        data={tariffPoints}
        nowMs={toMs}
        hoursBack={24}
        hoursForward={0}
        xAxisTickIntervalMinutes={30}
      />
      <GridRatesChart
        data={tariffPoints}
        nowMs={toMs}
        hoursBack={24}
        hoursForward={0}
        xAxisTickIntervalMinutes={30}
      />

      <Typography variant="h6" sx={{ mt: 3 }}>Site Headroom</Typography>
      <SiteHeadroomChart
        gridTimeline={gridPowerTimeline}
        history={headroomHistory}
        nowMs={toMs}
        hoursBack={24}
        hoursForward={0}
        xAxisTickIntervalMinutes={30}
      />

      {[...ticksByAsset.entries()].map(([assetId, points]) => {
        const chartSpec = assetChartSpec(assetTypeOf(sim, assetId));
        const forecast = forecastByAsset[assetId];
        return (
          <Box key={assetId} sx={{ mt: 2 }} data-testid={`history-asset-chart-${assetId}`}>
            <Typography variant="subtitle1">{assetLabel(sim, assetId)}</Typography>
            <AssetTimelineChart
              data={points}
              color={assetColor(sim, assetId)}
              nowMs={toMs}
              hoursBack={24}
              hoursForward={0}
              stateKey={chartSpec.stateKey}
              shadings={chartSpec.shadings}
              shadingMaxGapMs={HISTORY_MAX_GAP_MS}
              nearForecast={forecast?.filter((s) => s.lead_kind === "near")}
              farForecast={forecast?.filter((s) => s.lead_kind === "far")}
              xAxisTickIntervalMinutes={30}
            />
          </Box>
        );
      })}

      <HistoryLogTable
        title="Events received"
        kind="events"
        rowTestIdPrefix="history-event-row"
        rows={events.map((e) => ({ at: e.received_at, type: e.event_type, eventId: e.event_id }))}
        total={eventsPage.total}
        offset={eventsOffset}
        onOffsetChange={setEventsOffset}
      />
      <HistoryLogTable
        title="Reports sent"
        kind="reports"
        rowTestIdPrefix="history-report-row"
        rows={reports.map((r) => ({ at: r.sent_at, type: r.report_type, eventId: r.event_id }))}
        total={reportsPage.total}
        offset={reportsOffset}
        onOffsetChange={setReportsOffset}
      />

    </Box>
  );
}
