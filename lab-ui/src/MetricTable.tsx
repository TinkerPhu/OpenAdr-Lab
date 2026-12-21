/**
 * The Metrics pages' parts both UIs share (R-155): the heading, the empty
 * notice, and one table per Prometheus metric (its labels and value per series).
 * The VEN groups metrics under human labels; the VTN lists them by raw name.
 */

import { Paper, Table, TableBody, TableCell, TableContainer, TableHead, TableRow, Typography } from "@mui/material";
import { formatLabels, type MetricRow } from "./prometheus";

/** The parsed rows grouped by metric name, in the order the names first appear. */
export function metricsByName(rows: MetricRow[]): Map<string, MetricRow[]> {
  const map = new Map<string, MetricRow[]>();
  for (const row of rows) {
    const list = map.get(row.name) ?? [];
    list.push(row);
    map.set(row.name, list);
  }
  return map;
}

/** Page title and when the data was last fetched (`dataUpdatedAt` in epoch ms, 0 = never). */
export function MetricsHeading({ dataUpdatedAt }: { dataUpdatedAt: number }) {
  const lastUpdated = dataUpdatedAt ? new Date(dataUpdatedAt).toLocaleString() : "—";
  return (
    <div>
      <Typography variant="h5" data-testid="metrics-heading">
        Metrics
      </Typography>
      <Typography variant="body2" color="text.secondary" data-testid="metrics-last-updated">
        Last updated: {lastUpdated} (auto-refresh 10s)
      </Typography>
    </div>
  );
}

export function NoMetrics() {
  return (
    <Paper sx={{ p: 2 }}>
      <Typography color="text.secondary" data-testid="metrics-empty">
        No metrics available
      </Typography>
    </Paper>
  );
}

/**
 * One metric's series. `label` is the human name; when it differs from the raw
 * metric `name`, the raw name is shown under it so it still greps to the code.
 */
export function MetricTable({ name, label = name, rows }: { name: string; label?: string; rows: MetricRow[] }) {
  return (
    <TableContainer component={Paper}>
      <Table size="small" data-testid={`metrics-table-${name}`}>
        <TableHead>
          <TableRow>
            <TableCell colSpan={3}>
              {label === name ? (
                <Typography variant="subtitle2" sx={{ fontFamily: "monospace" }}>{name}</Typography>
              ) : (
                <>
                  <Typography variant="subtitle2">{label}</Typography>
                  <Typography
                    variant="caption"
                    color="text.secondary"
                    sx={{ fontFamily: "monospace" }}
                    data-testid={`metrics-raw-name-${name}`}
                  >
                    {name}
                  </Typography>
                </>
              )}
            </TableCell>
          </TableRow>
          <TableRow>
            <TableCell>Labels</TableCell>
            <TableCell align="right">Value</TableCell>
          </TableRow>
        </TableHead>
        <TableBody>
          {rows.map((row, i) => (
            <TableRow key={i}>
              <TableCell sx={{ fontFamily: "monospace", fontSize: "0.85rem" }}>
                {formatLabels(row.labels) || "—"}
              </TableCell>
              <TableCell align="right" sx={{ fontFamily: "monospace" }}>
                {Number.isNaN(row.value) ? "NaN" : row.value}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </TableContainer>
  );
}
