import { Alert, Stack, Table, TableBody, TableCell, TableHead, TableRow, Typography } from "@mui/material";
import { useSignalEffect } from "../api/hooks";
import type { SignalFreedom, VenSignalEffect } from "../api/types";

const MINUS = "−";
const signed = (n: number, digits = 1) => `${n < 0 ? MINUS : "+"}${Math.abs(n).toFixed(digits)}`;

/** "ev +7.0 / −7.0 kWh": what each asset planned more and less of. */
function assetMoves(e: VenSignalEffect): string {
  if (e.assets.length === 0) return "—";
  return e.assets
    .map((a) => `${a.asset} +${a.addedKwh.toFixed(1)} / ${MINUS}${a.removedKwh.toFixed(1)} kWh`)
    .join(", ");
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
export function SignalEffectTable({ eventId, since }: { eventId: string; since: string }) {
  const effect = useSignalEffect(eventId, since);
  if (effect.isError) {
    return (
      <Alert severity="info" data-testid="signal-effect-unavailable">
        The per-VEN effect cannot be read: the plan store or the event is not available.
      </Alert>
    );
  }
  if (!effect.data) return null;
  const { vens, freedom } = effect.data;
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
            <TableRow key={e.ven} data-testid={`signal-effect-${e.ven}`}>
              <TableCell>{e.ven}</TableCell>
              <TableCell>{e.beforePlanId === null ? "no plan before" : e.replanned ? "yes" : "not yet"}</TableCell>
              <TableCell>{e.hours.length === 0 ? "—" : `${signed(e.netChangeKwh)} kWh`}</TableCell>
              <TableCell data-testid={`signal-effect-${e.ven}-assets`}>{assetMoves(e)}</TableCell>
              <TableCell>{e.extraCostEur === null ? "—" : `${signed(e.extraCostEur, 2)} EUR`}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </Stack>
  );
}
