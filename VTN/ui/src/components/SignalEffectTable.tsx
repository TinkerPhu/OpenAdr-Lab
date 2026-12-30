import { useState } from "react";
import { Alert, Stack, Table, TableBody, TableCell, TableHead, TableRow, Typography } from "@mui/material";
import { useSignalEffect } from "../api/hooks";
import type { FleetPlan, SignalFreedom, VenSignalEffect } from "../api/types";
import { FleetPlanChart } from "./FleetPlanChart";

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
 * 2026-12-28), so a replan the VEN would have made anyway is counted too; freezing the forecasts
 * keeps that small. The numbers are the BFF's (`signal_effect`); this only lays them out.
 */
export function SignalEffectTable({ eventId, since, nowMs }: { eventId: string; since: string; nowMs: number }) {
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
  return (
    <Stack spacing={1} data-testid="signal-effect">
      <FreedomLine f={freedom} />
      <Table size="small">
        <TableHead>
          <TableRow>
            <TableCell>VEN</TableCell>
            <TableCell>Replanned</TableCell>
            <TableCell>Net change</TableCell>
            <TableCell>Assets moved</TableCell>
            <TableCell>Extra cost</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {vens.map((e) => (
            <TableRow
              key={e.ven}
              data-testid={`signal-effect-${e.ven}`}
              hover
              selected={e.ven === shown?.ven}
              onClick={() => setPicked(e.ven)}
              sx={{ cursor: "pointer" }}
            >
              <TableCell>{e.ven}</TableCell>
              <TableCell>{e.beforePlanId === null ? "no plan before" : e.replanned ? "yes" : "not yet"}</TableCell>
              <TableCell>{e.hours.length === 0 ? "—" : `${signed(e.netChangeKwh)} kWh`}</TableCell>
              <TableCell data-testid={`signal-effect-${e.ven}-assets`}>{assetMoves(e)}</TableCell>
              <TableCell>{e.extraCostEur === null ? "—" : `${signed(e.extraCostEur, 2)} EUR`}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
      {shown && plans ? (
        <Stack spacing={0.5} data-testid="signal-effect-ven-chart">
          <Typography variant="subtitle2" data-testid="signal-effect-ven-chart-title">
            {shown.ven}: its plan per hour, after the signal, and faint before it. Click a row for another VEN.
          </Typography>
          <FleetPlanChart plan={plans.after} reference={plans.before} nowMs={nowMs} />
        </Stack>
      ) : (
        <Typography variant="caption" color="text.secondary" data-testid="signal-effect-no-hours">
          No VEN has a compared hour yet: the chart appears once a targeted VEN has replanned.
        </Typography>
      )}
    </Stack>
  );
}
