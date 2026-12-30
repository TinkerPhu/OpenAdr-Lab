import { useEffect, useState } from "react";
import { Alert, Paper, Stack, Typography } from "@mui/material";
import { useAssumedTariffs, useFleetPower, useFleetSignals, usePlanAccuracy } from "../api/hooks";
import { PlanAccuracyNote } from "../components/PlanAccuracyNote";
import { errorHalfWidth } from "../utils/planAccuracy";
import { AdvisorPanel } from "../components/AdvisorPanel";
import { AdvisorRunLog } from "../components/AdvisorRunLog";
import { COCKPIT_WINDOW, fleetChartWindow } from "../components/fleetChartWindow";
import { FleetSignalChart } from "../components/FleetSignalChart";
import { ObjectiveControl } from "../components/ObjectiveControl";
import { SignalEffectPicker } from "../components/SignalEffectCard";
import { SignalWorkbench } from "../components/SignalWorkbench";
import { TargetEditor } from "../components/TargetEditor";
import { VenPicker } from "../components/VenPicker";
import { LIMIT_KIND, TARIFF_KIND } from "../utils/signalKinds";
import { useSteeringScope } from "../utils/useSteeringScope";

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
 * Steering the lab fleet from one page, the fleet cockpit (openspec `fleet-steering-page`,
 * docs/plans/roadmap/fleet_cockpit.md): choose the VENs, set their objective, shape the signals
 * they plan under (tariff and site limits), and state the fleet curve wanted, seeing the summed
 * plan against it hour by hour, and let the advisor tune the tariff toward it round by round.
 *
 * The cockpit looks ahead only: every chart on the page draws one window, the next 48 h
 * (`COCKPIT_WINDOW`), so a price or limit step sits above the plan change it causes. What already
 * happened is the Fleet page's.
 *
 * Every part is a shared component, also used where it first lived (the Tariff and Fleet pages);
 * this page only puts them side by side and hands them the chosen VENs and the window.
 *
 * Whom the page steers is one value, the scope (`steeringScope`): the whole fleet, a tag, or VENs
 * ticked one by one. It lives in the URL (`?scope=`), so a reload or a shared link keeps it, and
 * the workbenches publish to its targets.
 */
export function SteeringPage() {
  const live = useFleetPower();
  const nowMs = useMinuteClock();
  const vens = live.data?.vens ?? [];
  const { scope, setScope, tagged, selected, audience } = useSteeringScope(vens.map((v) => v.venName));
  const accuracy = usePlanAccuracy(selected);
  const signals = useFleetSignals(COCKPIT_WINDOW.backMinutes, COCKPIT_WINDOW.aheadMinutes);
  const assumedTariffs = useAssumedTariffs(COCKPIT_WINDOW.aheadMinutes);
  const window = fleetChartWindow(nowMs, COCKPIT_WINDOW.backMinutes, COCKPIT_WINDOW.aheadMinutes);
  const signalChart = (kind: typeof TARIFF_KIND) => (
    <FleetSignalChart
      kind={kind}
      signals={signals.data}
      assumed={assumedTariffs.data}
      loading={signals.isLoading || assumedTariffs.isLoading}
      windowMinutes={COCKPIT_WINDOW.backMinutes}
      aheadMinutes={COCKPIT_WINDOW.aheadMinutes}
      tickMinutes={COCKPIT_WINDOW.tickMinutes}
      nowMs={nowMs}
    />
  );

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
        <VenPicker vens={tagged} scope={scope} onChange={setScope} />
        <ObjectiveControl vens={vens} selected={selected} />
      </Paper>

      <Paper sx={{ p: 2 }} data-testid="steering-target-card">
        <Typography variant="h6">The next 48 h</Typography>
        <Typography variant="caption" color="text.secondary">
          The signals in force, and the plan of {selected.length === 0 ? "every VEN" : "the chosen VENs"} against
          the target, on one time axis.
        </Typography>
        <Typography variant="subtitle2" color="text.secondary" sx={{ mt: 1 }}>
          Tariff
        </Typography>
        {signalChart(TARIFF_KIND)}
        <Typography variant="subtitle2" color="text.secondary" sx={{ mt: 1 }}>
          Limits
        </Typography>
        {signalChart(LIMIT_KIND)}
        <Typography variant="subtitle2" color="text.secondary" sx={{ mt: 1 }}>
          Fleet plan and target
        </Typography>
        <Typography variant="caption" color="text.secondary">
          Net power, positive = import. Drag the green line or use the arrows.
        </Typography>
        <TargetEditor
          vens={selected}
          nowMs={nowMs}
          bandKw={accuracy.data ? errorHalfWidth(accuracy.data, nowMs) : undefined}
          window={window}
          tickMinutes={COCKPIT_WINDOW.tickMinutes}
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

      <Paper sx={{ p: 2 }} data-testid="steering-effect-card">
        <Typography variant="h6">A signal's effect</Typography>
        <Typography variant="caption" color="text.secondary">
          Pick any event on the VTN: what each targeted VEN planned just before it was created, against
          its plan now, per hour and asset.
        </Typography>
        <SignalEffectPicker nowMs={nowMs} />
      </Paper>

      <Paper sx={{ p: 2 }} data-testid="steering-run-log-card">
        <Typography variant="h6">Run log</Typography>
        <Typography variant="caption" color="text.secondary">
          Every advisor run the BFF keeps, newest first; the CSV has one row per round and hour.
        </Typography>
        <AdvisorRunLog />
      </Paper>

      <SignalWorkbench
        kind={TARIFF_KIND}
        idPrefix="steer-tariff"
        window={COCKPIT_WINDOW}
        newDraftHours={48}
        audience={audience}
      />
      <SignalWorkbench
        kind={LIMIT_KIND}
        idPrefix="steer-limit"
        window={COCKPIT_WINDOW}
        newDraftHours={48}
        audience={audience}
      />
    </Stack>
  );
}
