import { Link, Table, TableBody, TableCell, TableHead, TableRow, Typography } from "@mui/material";
import { useSteeringRuns } from "../api/hooks";
import { useBffContext } from "../api/bffContext";

const kw = (v: number | null) => (v === null ? "—" : `${v.toFixed(1)} kW`);

/**
 * The advisor's run log: every kept run, newest first, with how far it closed the gap and a CSV
 * of its rounds and hours (`GET /api/steering/runs/{id}/csv`). Reads only the BFF's list.
 */
export function AdvisorRunLog() {
  const runs = useSteeringRuns();
  const { api } = useBffContext();
  if (runs.isError) return null;
  if (!runs.data || runs.data.length === 0) {
    return (
      <Typography variant="body2" color="text.secondary" data-testid="advisor-run-log-empty">
        No advisor run kept yet.
      </Typography>
    );
  }
  return (
    <Table size="small" data-testid="advisor-run-log">
      <TableHead>
        <TableRow>
          <TableCell>Run</TableCell>
          <TableCell>Started</TableCell>
          <TableCell>VENs</TableCell>
          <TableCell>State</TableCell>
          <TableCell>Rounds</TableCell>
          <TableCell>Gap before → after</TableCell>
          <TableCell>Forecasts</TableCell>
          <TableCell />
        </TableRow>
      </TableHead>
      <TableBody>
        {runs.data.map((r) => (
          <TableRow key={r.id} data-testid={`advisor-run-log-${r.id}`}>
            <TableCell>{r.id}</TableCell>
            <TableCell>{new Date(r.createdAt).toLocaleString()}</TableCell>
            <TableCell>{r.vens.length === 0 ? "every VEN" : r.vens.join(", ")}</TableCell>
            <TableCell>{r.state}</TableCell>
            <TableCell>{r.rounds}</TableCell>
            <TableCell>
              {kw(r.baselineGapKw)} → {kw(r.lastGapKw)}
            </TableCell>
            <TableCell>{r.frozen ? "frozen" : "live"}</TableCell>
            <TableCell>
              <Link href={api.steeringRunCsvUrl(r.id)} data-testid={`advisor-run-csv-${r.id}`}>
                CSV
              </Link>
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}
