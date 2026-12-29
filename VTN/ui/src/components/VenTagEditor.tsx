import { useState } from "react";
import { Alert, Chip, Stack, TextField } from "@mui/material";
import { useSetVenTags } from "../api/hooks";
import type { Ven } from "../api/types";
import { tagsOf } from "../utils/steeringScope";

/**
 * A VEN's tags, the groups it is steered in: one chip per tag to remove it, and a field to add
 * one (Enter). A tag is a target the VTN's VEN object carries besides the VEN's own name, so an
 * event targeted at it reaches the VEN; the BFF refuses a tag that is another VEN's name and says
 * why, shown here as it is.
 */
export function VenTagEditor({ ven }: { ven: Ven }) {
  const setTags = useSetVenTags();
  const [draft, setDraft] = useState("");
  const name = ven.venName ?? ven.id;
  const tags = tagsOf({ venName: name, targets: ven.targets ?? [name] });
  const save = (next: string[]) => setTags.mutate({ id: ven.id, tags: next });
  return (
    <Stack direction="row" spacing={0.5} alignItems="center" flexWrap="wrap" useFlexGap data-testid={`ven-tags-${name}`}>
      {tags.map((t) => (
        <Chip
          key={t}
          label={t}
          size="small"
          onDelete={() => save(tags.filter((x) => x !== t))}
          data-testid={`ven-tag-${name}-${t}`}
        />
      ))}
      <TextField
        size="small"
        variant="standard"
        placeholder="add tag"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          const tag = draft.trim();
          if (e.key === "Enter" && tag !== "") {
            save([...tags, tag]);
            setDraft("");
          }
        }}
        inputProps={{ "data-testid": `ven-tag-input-${name}`, "aria-label": `Add a tag to ${name}` }}
        sx={{ width: 110 }}
      />
      {setTags.isError && (
        <Alert severity="error" data-testid={`ven-tags-error-${name}`}>
          {setTags.error.message}
        </Alert>
      )}
    </Stack>
  );
}
