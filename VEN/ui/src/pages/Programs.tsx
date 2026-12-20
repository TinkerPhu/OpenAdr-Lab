import { useMemo, useState } from "react";
import {
  List, ListItem, ListItemText, Paper, Stack, Typography,
} from "@mui/material";
import { usePrograms } from "../api/hooks";
import { SearchField } from "@lab/ui/SearchField";

export function ProgramsPage() {
  const { data: programs = [], dataUpdatedAt } = usePrograms();
  const [query, setQuery] = useState("");

  const filtered = useMemo(() => {
    return programs.filter((p) => {
      const hay = `${p.id} ${p.programName ?? ""}`.toLowerCase();
      return hay.includes(query.toLowerCase());
    });
  }, [programs, query]);

  const lastUpdated = dataUpdatedAt ? new Date(dataUpdatedAt).toLocaleString() : "—";

  return (
    <Stack spacing={2}>
      <div>
        <Typography
          variant="h5"
          data-testid="programs-heading"
        >
          Programs
        </Typography>
        <Typography
          variant="body2"
          color="text.secondary"
          data-testid="programs-last-updated"
        >
          Last updated: {lastUpdated}
        </Typography>
      </div>

      <Paper sx={{ p: 2 }}>
        <SearchField value={query} onChange={setQuery} noun="programs" />
      </Paper>

      <Paper>
        <List dense data-testid="programs-list">
          {filtered.map((p) => (
            <ListItem key={p.id} data-testid={`program-item-${p.id}`}>
              <ListItemText
                primary={p.programName ?? p.id}
                secondary={
                  // 3.1 dropped programLongName and programType; the audience is
                  // the useful thing to show in their place.
                  (p.targets?.length ? `targets: ${p.targets.join(", ")}` : "open — all VENs") +
                  ` · ${p.id}`
                }
              />
            </ListItem>
          ))}
          {filtered.length === 0 && (
            <ListItem data-testid="programs-empty">
              <ListItemText primary="No programs" />
            </ListItem>
          )}
        </List>
      </Paper>
    </Stack>
  );
}
