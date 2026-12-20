/**
 * The OpenADR reports list, as both UIs show it: a search box, one row per
 * report, and the report's JSON when a row is clicked.
 *
 * The VEN and VTN Reports pages each carried a copy of this (R-155). What the
 * two pages do differently with a report -- the VEN shows whether the VTN
 * accepted it and lets you edit it, the VTN lets you delete it -- comes in as
 * `extraColumns`, drawn after the columns every report has.
 */

import { useMemo, useState, type ReactNode } from "react";
import {
  Paper, Table, TableBody, TableCell, TableContainer, TableHead, TableRow, } from "@mui/material";
import { JsonDialog } from "./JsonDialog";
import { SearchField } from "./SearchField";

/** The report fields the table reads. Both UIs' `Report` types have them. */
export type ReportRow = {
  id: string;
  /** VTN-provisioned in 3.1, identifying the VEN that submitted the report; 3.0's programID is gone. */
  clientID?: string | null;
  eventID?: string | null;
  clientName?: string | null;
  reportName?: string | null;
  createdDateTime?: string | null;
};

/** A page-specific column, drawn after the shared ones. */
export type ReportColumn<R> = {
  header: string;
  align?: "right";
  cell: (report: R) => ReactNode;
};

type ReportsTableProps<R extends ReportRow> = {
  reports: R[];
  extraColumns?: ReportColumn<R>[];
};

/** True when the search text appears in any of the report's identifying fields (case-insensitive). */
export function reportMatches(report: ReportRow, query: string): boolean {
  const hay = [report.id, report.clientName, report.reportName, report.clientID, report.eventID]
    .map((field) => field ?? "")
    .join(" ")
    .toLowerCase();
  return hay.includes(query.toLowerCase());
}

const SHARED_COLUMNS = 5;

export function ReportsTable<R extends ReportRow>({ reports, extraColumns = [] }: ReportsTableProps<R>) {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<R | null>(null);

  const filtered = useMemo(() => reports.filter((r) => reportMatches(r, query)), [reports, query]);

  return (
    <>
      <Paper sx={{ p: 2 }}>
        <SearchField value={query} onChange={setQuery} noun="reports" />
      </Paper>

      <TableContainer component={Paper}>
        <Table size="small" data-testid="reports-table">
          <TableHead>
            <TableRow>
              <TableCell>Client Name</TableCell>
              <TableCell>Report Name</TableCell>
              <TableCell>Client ID</TableCell>
              <TableCell>Event ID</TableCell>
              <TableCell>Created</TableCell>
              {extraColumns.map((c) => (
                <TableCell key={c.header} align={c.align}>{c.header}</TableCell>
              ))}
            </TableRow>
          </TableHead>
          <TableBody>
            {filtered.map((r) => (
              <TableRow
                key={r.id}
                hover
                sx={{ cursor: "pointer" }}
                onClick={() => setSelected(r)}
                data-testid={`report-row-${r.id}`}
              >
                <TableCell>{r.clientName ?? "—"}</TableCell>
                <TableCell>{r.reportName ?? "—"}</TableCell>
                <TableCell sx={{ fontFamily: "monospace" }}>{r.clientID ?? "—"}</TableCell>
                <TableCell sx={{ fontFamily: "monospace" }}>{r.eventID ?? "—"}</TableCell>
                <TableCell>{r.createdDateTime ?? "—"}</TableCell>
                {extraColumns.map((c) => (
                  <TableCell key={c.header} align={c.align}>{c.cell(r)}</TableCell>
                ))}
              </TableRow>
            ))}
            {filtered.length === 0 && (
              <TableRow>
                <TableCell colSpan={SHARED_COLUMNS + extraColumns.length} align="center" data-testid="reports-empty">
                  No reports
                </TableCell>
              </TableRow>
            )}
          </TableBody>
        </Table>
      </TableContainer>

      <JsonDialog
        open={!!selected}
        title={selected ? `Report: ${selected.reportName ?? selected.id}` : "Report"}
        json={selected ?? {}}
        onClose={() => setSelected(null)}
      />
    </>
  );
}
