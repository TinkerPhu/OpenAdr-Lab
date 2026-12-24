import { useEffect, useState } from "react";
import { Alert, Paper, Stack, Typography } from "@mui/material";
import { useFleetPower, usePlanAccuracy } from "../api/hooks";
import { PlanAccuracyNote } from "../components/PlanAccuracyNote";
import { errorHalfWidth } from "../utils/planAccuracy";
import { AdvisorPanel } from "../components/AdvisorPanel";
import { ObjectiveControl } from "../components/ObjectiveControl";
import { SignalWorkbench } from "../components/SignalWorkbench";
import { TargetEditor } from "../components/TargetEditor";
import { VenPicker } from "../components/VenPicker";
import { LIMIT_KIND, TARIFF_KIND } from "../utils/signalKinds";

/** The clock, refreshed each minute. */
function useMinuteClock(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(id);
  }, []);
  return now;
}

/**
 * Steering the lab fleet from one page (openspec `fleet-steering-page`): choose the VENs, set
 * their objective, shape the signals they plan under (tariff and site limits), and state the fleet
 * curve wanted, seeing the summed plan against it hour by hour, and let the advisor tune the
 * tariff toward it round by round.
 *
 * Every part is a shared component, also used where it first lived (the Tariff and Fleet pages);
 * this page only puts them side by side and hands them the chosen VENs.
 */
export function SteeringPage() {
  const live = useFleetPower();
  const nowMs = useMinuteClock();
  const [selected, setSelected] = useState<string[]>([]);
  const vens = live.data?.vens ?? [];
  const accuracy = usePlanAccuracy(selected);

  return (
    <Stack spacing={2}>
      <Typography variant="h5" data-testid="steering-heading">
        Steering
      </Typography>

      <Paper sx={{ p: 2 }} data-testid="steering-vens-card">
        <Typography variant="h6">VENs</Typography>
        {live.isError && (
          <Alert severity="error" data-testid="steering-live-error">
            The fleet feed could not be read.
          </Alert>
        )}
        <VenPicker vens={vens.map((v) => v.venName)} selected={selected} onChange={setSelected} />
        <ObjectiveControl vens={vens} selected={selected} />
      </Paper>

      <Paper sx={{ p: 2 }} data-testid="steering-target-card">
        <Typography variant="h6">Target fleet curve</Typography>
        <Typography variant="caption" color="text.secondary">
          Net power, positive = import, summed over {selected.length === 0 ? "every VEN" : "the ticked VENs"}.
          Drag the green line or use the arrows.
        </Typography>
        <TargetEditor
          vens={selected}
          nowMs={nowMs}
          bandKw={accuracy.data ? errorHalfWidth(accuracy.data, nowMs) : undefined}
        />
        {accuracy.data && <PlanAccuracyNote accuracy={accuracy.data} />}
      </Paper>

      <Paper sx={{ p: 2 }} data-testid="steering-advisor-card">
        <Typography variant="h6">Advisor</Typography>
        <Typography variant="caption" color="text.secondary">
          Tunes the import and export price hour by hour toward the target, using the fleet itself:
          each round publishes, waits until the steered VENs have replanned, and measures again.
        </Typography>
        <AdvisorPanel vens={selected} nowMs={nowMs} />
      </Paper>

      <SignalWorkbench kind={TARIFF_KIND} idPrefix="steer-tariff" />
      <SignalWorkbench kind={LIMIT_KIND} idPrefix="steer-limit" />
    </Stack>
  );
}
