import { Alert, Table, TableBody, TableCell, TableHead, TableRow, Typography } from "@mui/material";
import type { PlanAccuracy } from "../api/types";

const day = (iso: string | null) => (iso ? new Date(iso).toLocaleDateString() : "—");
const kw = (v: number | null) => (v === null ? "—" : `${v.toFixed(1)} kW`);

/**
 * What the plan's error band is made of: per lead time, how far the summed plan of the steered
 * VENs was from their measured power, and over how many hours. A band without enough history says
 * so instead of showing a figure.
 */
export function PlanAccuracyNote({ accuracy }: { accuracy: PlanAccuracy }) {
  if (!accuracy.bands.some((b) => b.enough)) {
    return (
      <Alert severity="info" data-testid="plan-accuracy-none">
        Not enough history yet to say how far to trust the plan: no lead time has 24 comparable hours
        for these {accuracy.vens} VENs.
      </Alert>
    );
  }
  return (
    <>
      <Typography variant="caption" color="text.secondary" data-testid="plan-accuracy-window">
        Shaded: ± the plan's mean error for its lead time, plan against measured, {day(accuracy.windowFrom)} to{" "}
        {day(accuracy.windowTo)}, {accuracy.vens} VENs.
      </Typography>
      <Table size="small" data-testid="plan-accuracy-table">
        <TableHead>
          <TableRow>
            <TableCell>Plan made</TableCell>
            <TableCell>Mean error</TableCell>
            <TableCell>Bias</TableCell>
            <TableCell>Hours</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {accuracy.bands.map((b) => (
            <TableRow key={b.fromHours} data-testid={`plan-accuracy-${b.fromHours}`}>
              <TableCell>{b.label} ahead</TableCell>
              <TableCell>{b.enough ? kw(b.meanAbsErrorKw) : "not enough history"}</TableCell>
              <TableCell>{b.enough ? kw(b.biasKw) : "—"}</TableCell>
              <TableCell>{b.hours}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </>
  );
}
