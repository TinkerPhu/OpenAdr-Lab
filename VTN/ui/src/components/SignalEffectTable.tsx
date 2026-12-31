import { useState } from "react";
import { Alert, Stack, Typography } from "@mui/material";
import { useSignalEffect } from "../api/hooks";
import type { FleetPlan, SignalFreedom, VenSignalEffect } from "../api/types";
import { FleetPlanChart } from "./FleetPlanChart";
import { HourStrip } from "./HourStrip";
import { hourSlices, selectModeOf, sliceRanges, type SelectMode, type Slices } from "../utils/dayPattern";
import type { CursorKeys } from "@lab/ui/TimeSeriesChart";

const HOUR_MS = 3_600_000;

const MINUS = "−";
const signed = (n: number, digits = 1) => `${n < 0 ? MINUS : "+"}${Math.abs(n).toFixed(digits)}`;

/** "ev +7.0 / −7.0 kWh": what each asset planned more and less of. */
function assetMoves(e: VenSignalEffect): string {
  if (e.assets.length === 0) return "—";
  return e.assets
    .map((a) => `${a.asset} +${a.addedKwh.toFixed(1)} / ${MINUS}${a.removedKwh.toFixed(1)} kWh`)
    .join(", ");
}

/**
 * One VEN's compared hours as the two plans `FleetPlanChart` draws: after (the plan) against before
 * (the reference). An hour's net power splits into import (positive) and export (negative).
 */
export function venEffectPlans(e: VenSignalEffect): { after: FleetPlan; before: FleetPlan } {
  const plan = (kw: (h: VenSignalEffect["hours"][number]) => number): FleetPlan => ({
    at: e.hours[0]?.start ?? "",
    stepSeconds: 3600,
    points: e.hours.map((h) => ({
      ts: h.start,
      netImportKw: Math.max(kw(h), 0),
      netExportKw: Math.max(-kw(h), 0),
      contributingVens: 1,
    })),
    plans: [],
    vensWithoutPlan: [],
  });
  return { after: plan((h) => h.afterKw), before: plan((h) => h.beforeKw) };
}

/** A click or drag on a plan chart as the page's selection: the hours from the first to the last. */
export function hourRange(onSelect: (slices: number[], mode: SelectMode) => void) {
  return (fromMs: number, toMs: number, keys: CursorKeys) => onSelect(hourSlices(fromMs, toMs), selectModeOf(keys));
}

/** A change's shade: red for more import, green for less, stronger with size (full at 5 kW). */
export function changeShade(kw: number | null): string | undefined {
  if (kw === null || Math.abs(kw) < 0.05) return undefined;
  const alpha = Math.min(Math.abs(kw) / 5, 1) * 0.45 + 0.05;
  return kw > 0 ? `rgba(211, 47, 47, ${alpha.toFixed(2)})` : `rgba(46, 125, 50, ${alpha.toFixed(2)})`;
}

function FreedomLine({ f }: { f: SignalFreedom }) {
  const parts = [
    f.envelopeCutKwh !== null ? `envelope cut ${f.envelopeCutKwh.toFixed(1)} kWh` : null,
    `${f.venHoursTouched.toFixed(0)} VEN-hours touched`,
    f.extraCostEur !== null ? `extra cost ${signed(f.extraCostEur, 2)} EUR` : "extra cost unknown",
  ].filter(Boolean);
  return (
    <Typography variant="body2" data-testid="signal-effect-freedom">
      Freedom taken: {parts.join(" · ")}
    </Typography>
  );
}

/**
 * What one published signal did to each targeted VEN: whether it replanned, the energy its plan
 * moved and which assets moved it, and what the new plan costs more, at the tariffs each plan was
 * made with. "Before" is the plan the VEN had stored just before the signal (operator decision
 * 2026-12-28), so a replan the VEN would have made anyway is counted too. The numbers are the
 * BFF's (`signal_effect`); this only lays them out. Its hours share the page's selection: a click
 * on an hour selects it everywhere, and the selected hours are marked here.
 */
export function SignalEffectTable({
  eventId,
  since,
  nowMs,
  window,
  tickMinutes,
  selection,
  onSelect,
}: {
  eventId: string;
  since: string;
  nowMs: number;
  /** The page's time window: only its hours are shown, and the chart draws it. */
  window?: { tMin: number; tMax: number };
  tickMinutes?: number;
  /** The page's selection of time slices; absent: the hours are not selectable. */
  selection?: Slices;
  onSelect?: (slices: number[], mode: SelectMode) => void;
}) {
  const effect = useSignalEffect(eventId, since);
  const [picked, setPicked] = useState<string | null>(null);
  if (effect.isError) {
    return (
      <Alert severity="info" data-testid="signal-effect-unavailable">
        The per-VEN effect cannot be read: the plan store or the event is not available.
      </Alert>
    );
  }
  if (!effect.data) return null;
  const { vens, freedom } = effect.data;
  // The VEN whose hours are drawn: the one clicked, else the first with compared hours.
  const shown = vens.find((e) => e.ven === picked) ?? vens.find((e) => e.hours.length > 0);
  const plans = shown ? venEffectPlans(shown) : undefined;
  const inWindow = (start: string) =>
    !window || (Date.parse(start) + HOUR_MS > window.tMin && Date.parse(start) < window.tMax);
  const hourStarts = [...new Set(vens.flatMap((e) => e.hours.map((h) => h.start)))].filter(inWindow).sort();
  return (
    <Stack spacing={1} data-testid="signal-effect">
      <FreedomLine f={freedom} />
      <HourStrip
        testId="signal-effect-matrix"
        minCellWidth={40}
        columns={hourStarts.map((start) => {
          const hour = hourSlices(Date.parse(start), Date.parse(start));
          return {
            start,
            testId: `signal-effect-hour-${start}`,
            selected: !!selection && hour.some((q) => selection.has(q)),
            onClick: onSelect
              ? (e: { shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }) => onSelect(hour, selectModeOf(e))
              : undefined,
          };
        })}
        rows={vens.map((e) => {
          const change = (i: number) => {
            const h = e.hours.find((x) => x.start === hourStarts[i]);
            return h ? h.afterKw - h.beforeKw : null;
          };
          return {
            label: e.ven,
            testId: `signal-effect-${e.ven}`,
            selected: e.ven === shown?.ven,
            onClick: () => setPicked(e.ven),
            cell: (i: number) => {
              const d = change(i);
              return d === null ? "" : Math.abs(d) < 0.05 ? "·" : signed(d);
            },
            cellBackground: (i: number) => changeShade(change(i)),
          };
        })}
        trailing={[
          {
            header: "Replanned",
            cell: (r) => (vens[r].beforePlanId === null ? "no plan before" : vens[r].replanned ? "yes" : "not yet"),
          },
          { header: "Net kWh", cell: (r) => (vens[r].hours.length === 0 ? "—" : signed(vens[r].netChangeKwh)) },
          { header: "Extra EUR", cell: (r) => (vens[r].extraCostEur === null ? "—" : signed(vens[r].extraCostEur, 2)) },
          {
            header: "Assets moved",
            cell: (r) => <span data-testid={`signal-effect-${vens[r].ven}-assets`}>{assetMoves(vens[r])}</span>,
          },
        ]}
      />
      <Typography variant="caption" color="text.secondary">
        Per hour, the change of each VEN&apos;s planned net power in kW (after − before; red: more import,
        green: less). Click a VEN for its chart.{window ? " The totals count every compared hour since the signal, also those before the page's window." : ""}
      </Typography>
      {shown && plans ? (
        <Stack spacing={0.5} data-testid="signal-effect-ven-chart">
          <Typography variant="subtitle2" data-testid="signal-effect-ven-chart-title">
            {shown.ven}: its plan per hour, after the signal, and faint before it. Click another VEN above.
          </Typography>
          <FleetPlanChart
            plan={plans.after}
            reference={plans.before}
            nowMs={nowMs}
            window={window}
            tickMinutes={tickMinutes}
            highlights={selection && window ? sliceRanges(selection, window.tMin, window.tMax) : []}
            onCursorRange={onSelect ? hourRange(onSelect) : undefined}
          />
        </Stack>
      ) : (
        <Typography variant="caption" color="text.secondary" data-testid="signal-effect-no-hours">
          No VEN has a compared hour yet: the chart appears once a targeted VEN has replanned.
        </Typography>
      )}
    </Stack>
  );
}
