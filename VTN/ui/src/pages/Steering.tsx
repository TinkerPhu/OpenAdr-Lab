import { useEffect, useState } from "react";
import { useSearchParams } from "react-router-dom";
import {
  Alert,
  Box,
  Paper,
  Stack,
  Tab,
  Tabs,
  Typography,
} from "@mui/material";
import { useAssumedTariffs, useFleetPower, useFleetSignals } from "../api/hooks";
import { COCKPIT_WINDOW } from "../components/fleetChartWindow";
import { FleetSignalChart } from "../components/FleetSignalChart";
import { ObjectiveControl } from "../components/ObjectiveControl";
import { SignalEffectPicker } from "../components/SignalEffectCard";
import { SignalWorkbench } from "../components/SignalWorkbench";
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

/** The levers of the "Act" section, as tabs; the chosen one is kept in the URL (`?lever=`). */
const LEVERS = [
  { id: "tariff", label: "Tariff" },
  { id: "limits", label: "Limits" },
] as const;
type Lever = (typeof LEVERS)[number]["id"];

function useLever(): [Lever, (l: Lever) => void] {
  const [params, setParams] = useSearchParams();
  const raw = params.get("lever");
  const lever: Lever = LEVERS.some((l) => l.id === raw) ? (raw as Lever) : "tariff";
  const setLever = (l: Lever) =>
    setParams(
      (prev) => {
        const next = new URLSearchParams(prev);
        if (l === "tariff") next.delete("lever");
        else next.set("lever", l);
        return next;
      },
      { replace: true },
    );
  return [lever, setLever];
}

/** A numbered section heading: the page reads top to bottom in the order of the stories (UC 16). */
function SectionTitle({ n, title }: { n: number; title: string }) {
  return (
    <Typography variant="h6" sx={{ whiteSpace: "nowrap" }}>
      {n} · {title}
    </Typography>
  );
}

/**
 * Steering the lab fleet from one page, the fleet cockpit (openspec `fleet-steering-page`,
 * docs/plans/roadmap/fleet_cockpit.md): choose the VENs, set their objective, shape the signals
 * they plan under (tariff and site limits), and see how each VEN replanned.
 *
 * The cockpit looks ahead only: every chart on the page draws one window, the next 48 h
 * (`COCKPIT_WINDOW`), so a price or limit step sits above the plan change it causes. What already
 * happened is the Fleet page's.
 *
 * Every part is a shared component, also used where it first lived (the Tariff and Fleet pages);
 * this page only puts them side by side and hands them the chosen VENs and the window. It reads in
 * the order a visit needs (UC 16's stories): 1 whom (kept in view), 2 the signals of the next 48 h,
 * 3 act (a tariff or a limit, one lever at a time), 4 the outcome.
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
  const signals = useFleetSignals(COCKPIT_WINDOW.backMinutes, COCKPIT_WINDOW.aheadMinutes);
  const assumedTariffs = useAssumedTariffs(COCKPIT_WINDOW.aheadMinutes);
  const [lever, setLever] = useLever();
  const signalChart = (kind: typeof TARIFF_KIND) => (
    <FleetSignalChart
      kind={kind}
      envelopeVens={kind === LIMIT_KIND ? selected : undefined}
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

      <Paper
        sx={{ p: 1.5, position: "sticky", top: 0, zIndex: 3 }}
        elevation={3}
        data-testid="steering-vens-card"
      >
        <Stack direction="row" spacing={2} alignItems="flex-start" flexWrap="wrap" useFlexGap>
          <SectionTitle n={1} title="Whom" />
          <Stack spacing={1} sx={{ flex: 1, minWidth: 320 }}>
            {live.isError && (
              <Alert severity="error" data-testid="steering-live-error">
                The fleet feed could not be read.
              </Alert>
            )}
            <VenPicker vens={tagged} scope={scope} onChange={setScope} />
            <ObjectiveControl vens={vens} selected={selected} />
          </Stack>
        </Stack>
      </Paper>

      <Paper sx={{ p: 2 }} data-testid="steering-target-card">
        <SectionTitle n={2} title="The next 48 h: signals" />
        <Typography variant="caption" color="text.secondary">
          The signals in force for {selected.length === 0 ? "every VEN" : "the chosen VENs"}, on one time axis.
        </Typography>
        <Typography variant="subtitle2" color="text.secondary" sx={{ mt: 1 }}>
          Tariff
        </Typography>
        {signalChart(TARIFF_KIND)}
        <Typography variant="subtitle2" color="text.secondary" sx={{ mt: 1 }}>
          Limits
        </Typography>
        {signalChart(LIMIT_KIND)}
      </Paper>

      <Paper sx={{ p: 2 }} data-testid="steering-act-card">
        <SectionTitle n={3} title="Act: publish a tariff or a limit" />
        <Tabs value={lever} onChange={(_, v: Lever) => setLever(v)} sx={{ mb: 1 }}>
          {LEVERS.map((l) => (
            <Tab key={l.id} value={l.id} label={l.label} data-testid={`steering-lever-${l.id}`} />
          ))}
        </Tabs>
        <Box hidden={lever !== "tariff"}>
          <SignalWorkbench
            kind={TARIFF_KIND}
            idPrefix="steer-tariff"
            window={COCKPIT_WINDOW}
            newDraftHours={48}
            audience={audience}
          />
        </Box>
        <Box hidden={lever !== "limits"}>
          <SignalWorkbench
            kind={LIMIT_KIND}
            idPrefix="steer-limit"
            window={COCKPIT_WINDOW}
            newDraftHours={48}
            audience={audience}
          />
        </Box>
      </Paper>

      <Paper sx={{ p: 2 }} data-testid="steering-effect-card">
        <SectionTitle n={4} title="Outcome: a signal's effect" />
        <Typography variant="caption" color="text.secondary">
          Opens on the newest event of the last day; pick any other. What each targeted VEN planned just
          before the event was created, against its plan now, per hour and asset.
        </Typography>
        <SignalEffectPicker nowMs={nowMs} window={COCKPIT_WINDOW} />
      </Paper>

    </Stack>
  );
}
