import { useState } from "react";
import {
  Checkbox,
  Chip,
  FormControlLabel,
  Stack,
  Typography,
} from "@mui/material";
import { byVenName } from "../utils/venOrder";
import {
  WHOLE_FLEET,
  fleetTags,
  scopeLabel,
  scopeVens,
  tagsOf,
  toggleVen,
  type SteeringScope,
  type TaggedVen,
} from "../utils/steeringScope";

/**
 * Choose whom a steering action is for (`SteeringScope`): the whole fleet, the VENs of one tag, or
 * VENs ticked one by one. The whole fleet is the default and is shown chosen, so an empty row of
 * boxes reads as "every VEN" rather than "none". Tags are set on the Vens page.
 */
export function VenPicker({
  vens,
  scope,
  onChange,
}: {
  vens: TaggedVen[];
  scope: SteeringScope;
  onChange: (scope: SteeringScope) => void;
}) {
  const ordered = byVenName(vens, (v) => v.venName);
  const ticked = scopeVens(scope, vens);
  const tags = fleetTags(vens);
  // The 20 checkboxes take room most visits do not need (the whole fleet is the usual case), so
  // they open on "Single VENs" and stay open while VENs are ticked.
  const [opened, setOpened] = useState(false);
  const open = opened || scope.kind === "vens";
  return (
    <Stack spacing={1} data-testid="ven-picker">
      <Stack
        direction="row"
        spacing={1}
        alignItems="center"
        flexWrap="wrap"
        useFlexGap
      >
        <Chip
          label="Whole fleet"
          size="small"
          color={scope.kind === "fleet" ? "primary" : "default"}
          variant={scope.kind === "fleet" ? "filled" : "outlined"}
          onClick={() => onChange(WHOLE_FLEET)}
          data-testid="ven-picker-fleet"
        />
        {tags.map((tag) => {
          const chosen = scope.kind === "tag" && scope.tag === tag;
          const n = vens.filter((v) => tagsOf(v).includes(tag)).length;
          return (
            <Chip
              key={tag}
              label={`${tag} (${n})`}
              size="small"
              color={chosen ? "primary" : "default"}
              variant={chosen ? "filled" : "outlined"}
              onClick={() => onChange({ kind: "tag", tag })}
              data-testid={`ven-picker-tag-${tag}`}
            />
          );
        })}
        <Chip
          label="Single VENs…"
          size="small"
          color={scope.kind === "vens" ? "primary" : "default"}
          variant={open ? "filled" : "outlined"}
          onClick={() => setOpened(!open)}
          data-testid="ven-picker-single"
        />
        <Typography variant="body2" data-testid="ven-picker-summary">
          {scopeLabel(scope, vens)}
        </Typography>
      </Stack>
      {open && (
        <Typography variant="caption" color="text.secondary">
          Tick VENs to narrow it to them; tags are set on the Vens page.
        </Typography>
      )}
      {open && (
        <Stack direction="row" flexWrap="wrap" useFlexGap>
          {ordered.map((v) => (
            <FormControlLabel
              key={v.venName}
              label={v.venName}
              control={
                <Checkbox
                  size="small"
                  checked={ticked.includes(v.venName)}
                  onChange={() => onChange(toggleVen(scope, v.venName, vens))}
                  inputProps={{
                    "aria-label": v.venName,
                    ...({ "data-testid": `ven-pick-${v.venName}` } as object),
                  }}
                />
              }
            />
          ))}
        </Stack>
      )}
    </Stack>
  );
}
