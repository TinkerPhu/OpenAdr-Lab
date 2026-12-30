import type { MouseEvent, ReactNode } from "react";
import { Table, TableBody, TableCell, TableContainer, TableHead, TableRow } from "@mui/material";

/** One column of the strip: an hour (or interval) by its start. */
export type HourStripColumn = {
  start: string;
  /** Test id of the column's header cell. */
  testId?: string;
  selected?: boolean;
  /** A click on the header cell (e.g. to select intervals); `shiftKey` extends a selection. */
  onClick?: (e: MouseEvent) => void;
  /** Marks the header cell, e.g. an interval whose timing is invalid. */
  invalid?: boolean;
};

/** One quantity of the strip: its label and what each column shows for it. */
export type HourStripRow = {
  label: ReactNode;
  testId?: string;
  cell: (i: number) => ReactNode;
  cellTestId?: (i: number) => string | undefined;
  /** Shading of a cell (a CSS colour), e.g. a change's sign and size. */
  cellBackground?: (i: number) => string | undefined;
  onClick?: () => void;
  selected?: boolean;
};

/** A column after the hours: a row's totals, which belong to no hour. */
export type HourStripTrailing = { header: string; cell: (row: number) => ReactNode };

const pad = (n: number) => String(n).padStart(2, "0");

/** The calendar day a column belongs to, and its label, in UTC or local time. */
function dayOf(start: string, utc: boolean): { key: string; label: string } {
  if (utc) return { key: start.slice(0, 10), label: `${start.slice(5, 10)} UTC` };
  const d = new Date(start);
  return {
    key: `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`,
    label: d.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" }),
  };
}

/** "18" for 18:00, "18:30" for an interval not on the hour. */
export function hourLabel(start: string, utc: boolean): string {
  const d = new Date(start);
  const [h, m] = utc ? [d.getUTCHours(), d.getUTCMinutes()] : [d.getHours(), d.getMinutes()];
  return m === 0 ? pad(h) : `${pad(h)}:${pad(m)}`;
}

/** Runs of consecutive columns on the same day: where each day starts and how many columns it has. */
export function dayRuns(columns: { start: string }[], utc: boolean): { first: number; span: number; label: string }[] {
  const runs: { first: number; span: number; label: string; key: string }[] = [];
  columns.forEach((c, i) => {
    const day = dayOf(c.start, utc);
    const last = runs[runs.length - 1];
    if (last && last.key === day.key) last.span += 1;
    else runs.push({ first: i, span: 1, label: day.label, key: day.key });
  });
  return runs.map(({ first, span, label }) => ({ first, span, label }));
}

const CELL = { px: 0.5, py: 0.25, fontSize: "0.75rem", whiteSpace: "nowrap" as const, textAlign: "center" as const };
const LABEL = {
  ...CELL,
  textAlign: "left" as const,
  position: "sticky" as const,
  left: 0,
  zIndex: 1,
  bgcolor: "background.paper",
  fontWeight: 500,
};
const DAY_EDGE = { borderLeft: 2, borderLeftColor: "divider" };

/**
 * Hours from left to right and the quantities as rows: the same order as the charts above it, so a
 * column sits under its hour and a 48-hour table takes three lines instead of 48. Day boundaries
 * are marked with a heavier rule and the day's name above its hours; the strip scrolls sideways in
 * its card and keeps the row labels in view. Every per-hour table on the Steering page is one.
 */
export function HourStrip({
  columns,
  rows,
  utc = false,
  testId,
  minCellWidth = 44,
  trailing = [],
}: {
  columns: HourStripColumn[];
  rows: HourStripRow[];
  /** Label hours and days in UTC (the tariff grid edits the wire's UTC intervals), else local. */
  utc?: boolean;
  testId?: string;
  minCellWidth?: number;
  /** Columns after the hours, for per-row totals. */
  trailing?: HourStripTrailing[];
}) {
  const runs = dayRuns(columns, utc);
  const dayStarts = new Set(runs.map((r) => r.first));
  const edge = (i: number) => (i > 0 && dayStarts.has(i) ? DAY_EDGE : {});
  return (
    <TableContainer sx={{ overflowX: "auto", maxWidth: "100%" }} data-testid={testId}>
      <Table size="small" sx={{ width: "auto" }}>
        <TableHead>
          <TableRow>
            <TableCell sx={LABEL} />
            {runs.map((r) => (
              <TableCell
                key={r.first}
                colSpan={r.span}
                sx={{ ...CELL, textAlign: "left", ...edge(r.first) }}
                data-testid={testId ? `${testId}-day-${r.first}` : undefined}
              >
                {r.label}
              </TableCell>
            ))}
            {trailing.length > 0 && <TableCell colSpan={trailing.length} sx={{ ...CELL, ...DAY_EDGE }} />}
          </TableRow>
          <TableRow>
            <TableCell sx={LABEL}>{utc ? "hour (UTC)" : "hour"}</TableCell>
            {columns.map((c, i) => (
              <TableCell
                key={c.start}
                data-testid={c.testId}
                onClick={c.onClick}
                sx={{
                  ...CELL,
                  minWidth: minCellWidth,
                  ...edge(i),
                  ...(c.onClick ? { cursor: "pointer", userSelect: "none" } : {}),
                  ...(c.selected ? { bgcolor: "action.selected" } : {}),
                  ...(c.invalid ? { color: "error.main" } : {}),
                }}
              >
                {hourLabel(c.start, utc)}
              </TableCell>
            ))}
            {trailing.map((tr, k) => (
              <TableCell key={tr.header} sx={{ ...CELL, ...(k === 0 ? DAY_EDGE : {}) }}>
                {tr.header}
              </TableCell>
            ))}
          </TableRow>
        </TableHead>
        <TableBody>
          {rows.map((row, r) => (
            <TableRow
              key={r}
              data-testid={row.testId}
              hover={!!row.onClick}
              selected={row.selected}
              onClick={row.onClick}
              sx={row.onClick ? { cursor: "pointer" } : undefined}
            >
              <TableCell component="th" scope="row" sx={LABEL}>
                {row.label}
              </TableCell>
              {columns.map((c, i) => (
                <TableCell
                  key={c.start}
                  data-testid={row.cellTestId?.(i)}
                  sx={{
                    ...CELL,
                    ...edge(i),
                    ...(c.selected ? { bgcolor: "action.selected" } : {}),
                    ...(row.cellBackground?.(i) ? { bgcolor: row.cellBackground(i) } : {}),
                  }}
                >
                  {row.cell(i)}
                </TableCell>
              ))}
              {trailing.map((tr, k) => (
                <TableCell key={tr.header} sx={{ ...CELL, ...(k === 0 ? DAY_EDGE : {}) }}>
                  {tr.cell(r)}
                </TableCell>
              ))}
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </TableContainer>
  );
}
