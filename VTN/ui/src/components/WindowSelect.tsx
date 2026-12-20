import { MenuItem, TextField } from "@mui/material";

/** The time-window picker of a VTN page's history card (Fleet, Signals): one select over the
 *  page's own window list, so the pages share its look and test-id pattern. */
export function WindowSelect({ windows, index, onChange, testId }: {
  windows: readonly { minutes: number; label: string }[];
  index: number;
  onChange: (index: number) => void;
  testId: string;
}) {
  return (
    <TextField
      select
      size="small"
      value={index}
      onChange={(e) => onChange(Number(e.target.value))}
      inputProps={{ "data-testid": testId }}
      sx={{ minWidth: 120 }}
    >
      {windows.map((w, i) => (
        <MenuItem key={w.minutes} value={i}>
          {w.label}
        </MenuItem>
      ))}
    </TextField>
  );
}
