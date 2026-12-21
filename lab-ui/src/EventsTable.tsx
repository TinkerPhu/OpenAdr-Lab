/**
 * The OpenADR events list, as both UIs show it (R-155): one row per event with
 * its name, program, priority, start and creation time; a click selects it.
 * The VEN adds what an event carries (payload type, intervals, status) after
 * the priority; the VTN adds its edit and delete buttons at the end.
 */

import {
  Paper, Table, TableBody, TableCell, TableContainer, TableHead, TableRow,
} from "@mui/material";
import { eventLabel } from "./oadrLabels";
import { formatDateTimeOrDash } from "./unitFormat";
import type { TableColumn } from "./TableColumn";

/** The event fields the table reads. Both UIs' `VtnEvent` types have them. */
export type EventRow = {
  id: string;
  eventName?: string | null;
  programID?: string | null;
  priority?: number | null;
  intervalPeriod?: { start?: string | null } | null;
  createdDateTime?: string | null;
};

type EventsTableProps<E extends EventRow> = {
  /** The events to list, already filtered by the page. */
  events: E[];
  /** Program id -> label (`programNames`); an unknown id is shown as is. */
  programNames: Map<string, string>;
  onSelect: (event: E) => void;
  /** Columns about the event's content, drawn after Priority. */
  detailColumns?: TableColumn<E>[];
  /** Columns drawn last (actions). */
  endColumns?: TableColumn<E>[];
};

const SHARED_COLUMNS = 5;

export function EventsTable<E extends EventRow>({
  events, programNames, onSelect, detailColumns = [], endColumns = [],
}: EventsTableProps<E>) {
  const header = (c: TableColumn<E>) => <TableCell key={c.header} align={c.align}>{c.header}</TableCell>;
  const cell = (e: E) => (c: TableColumn<E>) => <TableCell key={c.header} align={c.align}>{c.cell(e)}</TableCell>;
  return (
    <TableContainer component={Paper}>
      <Table size="small" data-testid="events-table">
        <TableHead>
          <TableRow>
            <TableCell>Event Name</TableCell>
            <TableCell>Program</TableCell>
            <TableCell>Priority</TableCell>
            {detailColumns.map(header)}
            <TableCell>Start</TableCell>
            <TableCell>Created</TableCell>
            {endColumns.map(header)}
          </TableRow>
        </TableHead>
        <TableBody>
          {events.map((e) => (
            <TableRow
              key={e.id}
              hover
              sx={{ cursor: "pointer" }}
              onClick={() => onSelect(e)}
              data-testid={`event-row-${e.id}`}
            >
              <TableCell>{eventLabel(e)}</TableCell>
              <TableCell>{e.programID ? (programNames.get(e.programID) ?? e.programID) : "—"}</TableCell>
              <TableCell>{e.priority != null ? e.priority : "—"}</TableCell>
              {detailColumns.map(cell(e))}
              <TableCell>{formatDateTimeOrDash(e.intervalPeriod?.start)}</TableCell>
              <TableCell>{e.createdDateTime ?? "—"}</TableCell>
              {endColumns.map(cell(e))}
            </TableRow>
          ))}
          {events.length === 0 && (
            <TableRow>
              <TableCell
                colSpan={SHARED_COLUMNS + detailColumns.length + endColumns.length}
                align="center"
                data-testid="events-empty"
              >
                No events
              </TableCell>
            </TableRow>
          )}
        </TableBody>
      </Table>
    </TableContainer>
  );
}
