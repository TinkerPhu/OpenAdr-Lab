import { useState } from "react";
import { Button, MenuItem, Stack, TextField, Typography } from "@mui/material";
import { useSetFleetObjective } from "../api/hooks";
import type { FleetVenLive } from "../api/types";
import { fleetObjectiveChoices } from "../utils/fleetObjective";

/**
 * Switch a group of VENs (or, with none chosen, every VEN) to one objective, one VEN at a time,
 * or release them. The BFF decides who is commanded (`fleet_command::fleet_targets`): all or
 * nothing, a VEN that has not declared its objectives skipped. Its refusal is shown as it is.
 *
 * The Fleet page uses it for the whole fleet; the Steering page passes the VENs ticked there.
 */
export function ObjectiveControl({
  vens,
  selected = [],
}: {
  /** The fleet as the live feed knows it: the choices are the objectives they declare. */
  vens: FleetVenLive[];
  /** The group to command; empty means every VEN. */
  selected?: string[];
}) {
  const setFleet = useSetFleetObjective();
  const [choice, setChoice] = useState("");
  const pool = selected.length > 0 ? vens.filter((v) => selected.includes(v.venName)) : vens;
  const choices = fleetObjectiveChoices(pool);
  const whom = selected.length > 0 ? `${selected.length} selected` : "all";
  return (
    <Stack direction="row" spacing={1} alignItems="center" mb={1} data-testid="fleet-objective-control">
      <TextField
        select
        size="small"
        label="Fleet objective"
        value={choices.includes(choice) ? choice : ""}
        onChange={(e) => setChoice(e.target.value)}
        inputProps={{ "data-testid": "fleet-objective-select" }}
        sx={{ minWidth: 180 }}
      >
        {choices.map((o) => (
          <MenuItem key={o} value={o}>
            {o}
          </MenuItem>
        ))}
      </TextField>
      <Button
        variant="contained"
        size="small"
        disabled={!choices.includes(choice)}
        onClick={() => setFleet.mutate({ objective: choice, vens: selected })}
        data-testid="fleet-objective-apply"
      >
        Apply to {whom}
      </Button>
      <Button
        size="small"
        onClick={() => setFleet.mutate({ objective: null, vens: selected })}
        data-testid="fleet-objective-release"
      >
        Release {whom}
      </Button>
      {setFleet.isError && (
        <Typography variant="caption" color="error" data-testid="fleet-objective-error">
          {(setFleet.error as Error).message}
        </Typography>
      )}
    </Stack>
  );
}
