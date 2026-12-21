import { useMemo, useState } from "react";
import { List, ListItem, ListItemText, Paper, Stack } from "@mui/material";
import { usePrograms } from "../api/hooks";
import { SearchField, matchesQuery } from "@lab/ui/SearchField";
import { PageHeading } from "@lab/ui/PageHeading";
import { programLabel } from "@lab/ui/oadrLabels";

export function ProgramsPage() {
  const { data: programs = [], dataUpdatedAt } = usePrograms();
  const [query, setQuery] = useState("");

  const filtered = useMemo(() => {
    return programs.filter((p) => matchesQuery(query, p.id, p.programName));
  }, [programs, query]);


  return (
    <Stack spacing={2}>
      <PageHeading title="Programs" id="programs" dataUpdatedAt={dataUpdatedAt} />

      <Paper sx={{ p: 2 }}>
        <SearchField value={query} onChange={setQuery} noun="programs" />
      </Paper>

      <Paper>
        <List dense data-testid="programs-list">
          {filtered.map((p) => (
            <ListItem key={p.id} data-testid={`program-item-${p.id}`}>
              <ListItemText
                primary={programLabel(p)}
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
