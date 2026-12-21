import { useMemo, useState } from "react";
import { Button, IconButton, Paper, Stack, ToggleButton, ToggleButtonGroup } from "@mui/material";
import EditIcon from "@mui/icons-material/Edit";
import DeleteIcon from "@mui/icons-material/Delete";
import AddIcon from "@mui/icons-material/Add";
import type { EventInput, VtnEvent } from "../api/types";
import { useEvents, usePrograms, useCreateEvent, useUpdateEvent, useDeleteEvent } from "../api/hooks";
import { JsonDialog } from "@lab/ui/JsonDialog";
import { EventFormDialog } from "../components/EventFormDialog";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { SearchField, matchesQuery } from "@lab/ui/SearchField";
import { PageHeading } from "@lab/ui/PageHeading";
import { eventLabel, programNames } from "@lab/ui/oadrLabels";
import { EventsTable } from "@lab/ui/EventsTable";

type ActiveFilter = "all" | "active" | "past";

export function EventsPage() {
  const [activeFilter, setActiveFilter] = useState<ActiveFilter>("all");
  const { data: events = [], dataUpdatedAt } = useEvents(
    activeFilter === "all" ? undefined : activeFilter === "active",
  );
  const { data: programs = [] } = usePrograms();
  const createMut = useCreateEvent();
  const updateMut = useUpdateEvent();
  const deleteMut = useDeleteEvent();

  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<VtnEvent | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [editTarget, setEditTarget] = useState<VtnEvent | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<VtnEvent | null>(null);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const programMap = useMemo(() => programNames(programs), [programs]);

  const filtered = useMemo(() => {
    return events.filter((e) =>
      matchesQuery(query, e.id, e.eventName, e.programID, e.programID ? programMap.get(e.programID) : undefined),
    );
  }, [events, query, programMap]);


  function handleCreate() {
    setEditTarget(null);
    setFormOpen(true);
  }

  function handleEdit(e: VtnEvent) {
    setEditTarget(e);
    setFormOpen(true);
  }

  function handleFormSubmit(input: EventInput) {
    if (editTarget) {
      updateMut.mutate({ id: editTarget.id, input }, { onSuccess: () => setFormOpen(false) });
    } else {
      createMut.mutate(input, { onSuccess: () => setFormOpen(false) });
    }
  }

  function handleDeleteConfirm() {
    if (deleteTarget) {
      deleteMut.mutate(deleteTarget.id, {
        onSuccess: () => { setDeleteTarget(null); setDeleteError(null); },
        onError: () => {
          setDeleteError(
            "Cannot delete this event — reports or other records reference it. " +
            "To end an active event, edit it and set a start time and duration instead."
          );
        },
      });
    }
  }

  return (
    <Stack spacing={2}>
      <Stack direction="row" alignItems="center" justifyContent="space-between">
        <PageHeading title="Events" id="events" dataUpdatedAt={dataUpdatedAt} />
        <Button
          variant="contained"
          startIcon={<AddIcon />}
          onClick={handleCreate}
          data-testid="create-event-btn"
        >
          Create
        </Button>
      </Stack>

      <Paper sx={{ p: 2 }}>
        <Stack direction="row" spacing={2} alignItems="center">
          <SearchField value={query} onChange={setQuery} noun="events" />
          <ToggleButtonGroup
            value={activeFilter}
            exclusive
            size="small"
            onChange={(_, value: ActiveFilter | null) => value && setActiveFilter(value)}
            data-testid="events-active-filter"
            aria-label="Filter events by active status"
          >
            <ToggleButton value="all" data-testid="events-filter-all">All</ToggleButton>
            <ToggleButton value="active" data-testid="events-filter-active">Active</ToggleButton>
            <ToggleButton value="past" data-testid="events-filter-past">Past</ToggleButton>
          </ToggleButtonGroup>
        </Stack>
      </Paper>

      <EventsTable
        events={filtered}
        programNames={programMap}
        onSelect={setSelected}
        endColumns={[
          {
            header: "Actions",
            align: "right",
            cell: (e) => (
              <>
                <IconButton
                  size="small"
                  onClick={(ev) => { ev.stopPropagation(); handleEdit(e); }}
                  data-testid={`edit-event-${e.id}`}
                  aria-label={`Edit ${eventLabel(e)}`}
                >
                  <EditIcon fontSize="small" />
                </IconButton>
                <IconButton
                  size="small"
                  onClick={(ev) => { ev.stopPropagation(); setDeleteTarget(e); }}
                  data-testid={`delete-event-${e.id}`}
                  aria-label={`Delete ${eventLabel(e)}`}
                >
                  <DeleteIcon fontSize="small" />
                </IconButton>
              </>
            ),
          },
        ]}
      />

      <JsonDialog
        open={!!selected}
        title={selected ? `Event: ${eventLabel(selected)}` : "Event"}
        json={selected ?? {}}
        onClose={() => setSelected(null)}
      />

      <EventFormDialog
        open={formOpen}
        event={editTarget}
        programs={programs}
        onSubmit={handleFormSubmit}
        onCancel={() => setFormOpen(false)}
        loading={createMut.isPending || updateMut.isPending}
      />

      <ConfirmDialog
        open={!!deleteTarget}
        title="Delete Event"
        message={`Delete "${deleteTarget ? eventLabel(deleteTarget) : ""}"? This cannot be undone.`}
        onConfirm={handleDeleteConfirm}
        onCancel={() => { setDeleteTarget(null); setDeleteError(null); }}
        loading={deleteMut.isPending}
        error={deleteError}
      />
    </Stack>
  );
}
