import { Button, Checkbox, FormControlLabel, Stack, Typography } from "@mui/material";
import { byVenName } from "../utils/venOrder";

/**
 * Tick the VENs a steering action is for. No tick means every VEN, the OpenADR reading of an empty
 * target list, so the label says which of the two it is.
 */
export function VenPicker({
  vens,
  selected,
  onChange,
}: {
  vens: string[];
  selected: string[];
  onChange: (selected: string[]) => void;
}) {
  const ordered = byVenName(vens, (v) => v);
  const toggle = (ven: string) =>
    onChange(selected.includes(ven) ? selected.filter((v) => v !== ven) : [...selected, ven]);
  return (
    <Stack spacing={1} data-testid="ven-picker">
      <Stack direction="row" spacing={1} alignItems="center">
        <Typography variant="body2" data-testid="ven-picker-summary">
          {selected.length === 0 ? `All ${vens.length} VENs` : `${selected.length} of ${vens.length} VENs`}
        </Typography>
        <Button size="small" onClick={() => onChange([])} data-testid="ven-picker-all">
          All
        </Button>
      </Stack>
      <Stack direction="row" flexWrap="wrap" useFlexGap>
        {ordered.map((v) => (
          <FormControlLabel
            key={v}
            label={v}
            control={
              <Checkbox
                size="small"
                checked={selected.includes(v)}
                onChange={() => toggle(v)}
                inputProps={{ "aria-label": v, ...({ "data-testid": `ven-pick-${v}` } as object) }}
              />
            }
          />
        ))}
      </Stack>
    </Stack>
  );
}
