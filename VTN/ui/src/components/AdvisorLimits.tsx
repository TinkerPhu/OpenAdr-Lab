import { Table, TableBody, TableCell, TableHead, TableRow, Typography } from "@mui/material";
import type { HourLimits } from "../api/types";

const hhmm = (iso: string) => new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/**
 * The import limits a round publishes (`steering_limits::split`), hour by hour: what the fleet is
 * held to, each VEN's share, and the excess no VEN had room for. Every number is the BFF's.
 */
export function LimitsTable({ hours, testId }: { hours: HourLimits[]; testId: string }) {
  if (hours.length === 0) {
    return (
      <Typography variant="body2" data-testid={`${testId}-none`}>
        No hour is above the target by more than the threshold, so no limit changes.
      </Typography>
    );
  }
  return (
    <Table size="small" data-testid={testId}>
      <TableHead>
        <TableRow>
          <TableCell>Hour</TableCell>
          <TableCell>Fleet limit</TableCell>
          <TableCell>Per VEN</TableCell>
          <TableCell>No room for</TableCell>
        </TableRow>
      </TableHead>
      <TableBody>
        {hours.map((h) => (
          <TableRow key={h.start} data-testid={`${testId}-${hhmm(h.start)}`}>
            <TableCell>{hhmm(h.start)}</TableCell>
            <TableCell>{h.fleetLimitKw.toFixed(1)} kW</TableCell>
            <TableCell>{h.limits.map((l) => `${l.ven} ${l.limitKw.toFixed(1)} kW`).join(", ")}</TableCell>
            <TableCell>{h.shortfallKw > 0 ? `${h.shortfallKw.toFixed(1)} kW` : "—"}</TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}
