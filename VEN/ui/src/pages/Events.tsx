import { useMemo, useState } from "react";
import { Chip, Paper, Stack } from "@mui/material";
import type { VtnEvent } from "../api/types";
import { useEvents, usePrograms } from "../api/hooks";
import { EventDetailPanel } from "../components/EventDetailPanel";
import { getEventStatus, statusColor } from "../utils/eventStatus";
import { SearchField, matchesQuery } from "@lab/ui/SearchField";
import { PageHeading } from "@lab/ui/PageHeading";
import { programNames } from "@lab/ui/oadrLabels";
import { EventsTable } from "@lab/ui/EventsTable";

function getPayloadType(event: VtnEvent): string {
  const intervals = event.intervals;
  if (!intervals || !Array.isArray(intervals) || intervals.length === 0) return "—";
  const payloads = intervals[0]?.payloads;
  if (!payloads || !Array.isArray(payloads) || payloads.length === 0) return "—";
  return payloads[0].type ?? "—";
}

export function EventsPage() {
  const { data: events = [], dataUpdatedAt } = useEvents();
  const { data: programs = [] } = usePrograms();
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<VtnEvent | null>(null);

  const programMap = useMemo(() => programNames(programs), [programs]);

  const filtered = useMemo(() => {
    return events.filter((e) =>
      matchesQuery(query, e.id, e.eventName, e.programID, e.programID ? programMap.get(e.programID) : undefined),
    );
  }, [events, query, programMap]);

  return (
    <Stack spacing={2}>
      <PageHeading title="Events" id="events" dataUpdatedAt={dataUpdatedAt} />

      <Paper sx={{ p: 2 }}>
        <SearchField value={query} onChange={setQuery} noun="events" />
      </Paper>

      <EventsTable
        events={filtered}
        programNames={programMap}
        onSelect={setSelected}
        detailColumns={[
          { header: "Payload Type", cell: (e) => getPayloadType(e) },
          { header: "Intervals", cell: (e) => (Array.isArray(e.intervals) ? e.intervals.length : "—") },
          {
            header: "Status",
            cell: (e) => {
              const status = getEventStatus(e);
              return (
                <Chip
                  label={status}
                  size="small"
                  color={statusColor(status)}
                  variant={status === "completed" ? "outlined" : "filled"}
                  data-testid={`event-status-${e.id}`}
                />
              );
            },
          },
        ]}
      />

      <EventDetailPanel
        open={!!selected}
        event={selected}
        programName={selected?.programID ? programMap.get(selected.programID) ?? null : null}
        onClose={() => setSelected(null)}
      />
    </Stack>
  );
}
