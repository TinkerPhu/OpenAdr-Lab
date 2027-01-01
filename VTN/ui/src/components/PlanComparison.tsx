import { useMemo, useState } from "react";
import { Alert, Button, Checkbox, Divider, ListItemText, Menu, MenuItem, Stack, Typography } from "@mui/material";
import { useFleetPlan, usePlannedSignals } from "../api/hooks";
import { planDelta, type DirectionDelta } from "../utils/planDelta";
import { instantBefore } from "../utils/fleetPlan";
import { planSignals } from "../utils/planSignals";
import { sliceRanges, type SelectMode, type Slices } from "../utils/dayPattern";
import { FleetPlanChart } from "./FleetPlanChart";
import { ReplanChips, startedOver } from "./ReplanChips";
import { hourRange } from "./SignalEffectTable";
import { localHhmm } from "@lab/ui/localTime";

const MINUS = "−";
const signed = (n: number) => `${n < 0 ? MINUS : "+"}${Math.abs(n).toFixed(1)}`;

/** One total: the plan now against the plan before, e.g. "Peak import 38.0 kW (was 61.0, −23.0)". */
function Total({ id, label, now, before, delta, unit }: { id: string; label: string; now: number; before: number; delta: number | null; unit: string }) {
  return (
    <Typography variant="body2" data-testid={`plan-delta-${id}`}>
      {label} <strong>{now.toFixed(1)} {unit}</strong>{" "}
      <Typography component="span" variant="caption" color="text.secondary">
        was {before.toFixed(1)}
        {delta !== null && `, ${signed(delta)}`}
      </Typography>
    </Typography>
  );
}

function Totals({ d, id, label }: { d: DirectionDelta; id: string; label: string }) {
  return (
    <>
      <Total id={`${id}-peak`} label={`Peak ${label}`} now={d.after.peakKw} before={d.before.peakKw} delta={d.deltaPeakKw} unit="kW" />
      <Total id={`${id}-energy`} label={`${label[0].toUpperCase()}${label.slice(1)}`} now={d.after.energyKwh} before={d.before.energyKwh} delta={d.deltaEnergyKwh} unit="kWh" />
    </>
  );
}

/** The Signals ▾ menu: which of the plans' signals are drawn, with All and None. */
function SignalsMenu({
  toggles,
  hidden,
  onChange,
}: {
  toggles: { id: string; label: string }[];
  hidden: ReadonlySet<string>;
  onChange: (hidden: Set<string>) => void;
}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  if (toggles.length === 0) return null;
  const flip = (id: string) => {
    const next = new Set(hidden);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    onChange(next);
  };
  return (
    <>
      <Button size="small" variant="outlined" onClick={(e) => setAnchor(e.currentTarget)} data-testid="plan-signals-menu">
        Signals ▾
      </Button>
      <Menu anchorEl={anchor} open={!!anchor} onClose={() => setAnchor(null)}>
        <Stack direction="row" spacing={1} sx={{ px: 2, py: 0.5 }}>
          <Button size="small" onClick={() => onChange(new Set())} data-testid="plan-signals-all">
            All
          </Button>
          <Button size="small" onClick={() => onChange(new Set(toggles.map((t) => t.id)))} data-testid="plan-signals-none">
            None
          </Button>
        </Stack>
        <Divider />
        {toggles.map((t) => (
          <MenuItem key={t.id} dense onClick={() => flip(t.id)} data-testid={`plan-signal-${t.id}`}>
            <Checkbox size="small" checked={!hidden.has(t.id)} sx={{ p: 0.5, mr: 1 }} />
            <ListItemText primary={t.label} />
          </MenuItem>
        ))}
      </Menu>
    </>
  );
}

/**
 * What a change did to the fleet's plans: the plan as of just before it, against the plan now, with
 * the signals each was made with faint behind them (solid now, dashed before; the Signals menu
 * picks which), the totals of both, and how far the targeted VENs are through replanning. The
 * change is a published signal (the event's own `createdDateTime`) or an objective switch (the first
 * VEN's `objectiveChangedAt`).
 *
 * Both plans come from `GET /api/fleet/plan`, which sums stored plans as of an instant, and both
 * plans' signals from `GET /api/fleet/planned-signals`, so a reload reproduces this and the page
 * keeps no copy. The comparison is the change's effect only once every targeted VEN has replanned;
 * the chips say how far that is.
 */
export function PlanComparison({
  changedAt,
  what = "the publish",
  targets,
  vens = [],
  eventId,
  nowMs,
  window,
  tickMinutes,
  selection,
  onSelect,
  height,
}: {
  /** When the change happened (ISO 8601). */
  changedAt: string;
  /** The change in words, after "just before": "the publish", "the objective switch". */
  what?: string;
  /** The VENs it targeted; empty means every VEN. */
  targets: string[];
  /** The VEN names whose signals are drawn (empty: every VEN). */
  vens?: string[];
  /** The event the change published; a VEN then counts as replanned only after it saw it. */
  eventId?: string;
  nowMs: number;
  /** Passed to the chart: the span to draw instead of the plans' own (see `FleetPlanChart`). */
  window?: { tMin: number; tMax: number };
  tickMinutes?: number;
  /** The page's selection of time slices, shaded on the chart; a click or drag on it selects. */
  selection?: Slices;
  onSelect?: (slices: number[], mode: SelectMode) => void;
  /** The chart's plot height in px (see `FleetPlanChart`). */
  height?: number;
}) {
  const changedMs = Date.parse(changedAt);
  const before = instantBefore(changedAt);
  const reference = useFleetPlan(before);
  // The BFF counts the replans (`replan_progress`), with the VENs' own "seen" trace for an event.
  const result = useFleetPlan(undefined, true, { since: changedAt, eventId, vens: targets });
  const aheadMinutes = window ? Math.max(0, Math.round((window.tMax - nowMs) / 60_000)) : 48 * 60;
  const signalsNow = usePlannedSignals(aheadMinutes);
  const signalsBefore = usePlannedSignals(aheadMinutes, before);
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  const signals = useMemo(
    () => ({ now: signalsNow.data, before: signalsBefore.data, vens }),
    [signalsNow.data, signalsBefore.data, vens],
  );
  const toggles = useMemo(
    () => (window ? planSignals([], signals.now, signals.before, vens, nowMs, window.tMin, window.tMax).toggles : []),
    [signals, vens, nowMs, window],
  );

  // A failed refresh keeps the last answer on screen (react-query keeps `data` beside `isError`);
  // only a comparison with nothing to show says the store is unavailable.
  if ((reference.isError && !reference.data) || (result.isError && !result.data)) {
    return (
      <Typography variant="body2" color="text.secondary" data-testid="plan-comparison-unavailable">
        No plan history: the telemetry store is not connected, so there is nothing to compare.
      </Typography>
    );
  }
  if (!reference.data || !result.data) {
    return (
      <Typography variant="body2" data-testid="plan-comparison-loading">
        Reading the fleet's plans…
      </Typography>
    );
  }
  if (reference.data.points.length === 0) {
    const missing = reference.data.vensWithoutPlan;
    return (
      <Alert severity="info" data-testid="plan-comparison-no-reference">
        No VEN had a plan stored just before {what}
        {missing.length > 0 && ` (${missing.slice(0, 5).join(", ")}${missing.length > 5 ? ", …" : ""})`}
        , so there is no earlier plan to compare with.
      </Alert>
    );
  }

  const delta = planDelta(reference.data, result.data);
  // Right after a new publish the card keeps the previous change's plans on screen until the new
  // ones arrive; only its progress starts over.
  const progress =
    result.data.replanProgress && result.isPlaceholderData ? startedOver(result.data.replanProgress) : result.data.replanProgress;

  return (
    <Stack spacing={1}>
      <Stack direction="row" spacing={3} alignItems="center" flexWrap="wrap" useFlexGap>
        {delta.window && (
          <>
            <Totals d={delta.import} id="import" label="import" />
            <Totals d={delta.export} id="export" label="export" />
          </>
        )}
        <SignalsMenu toggles={toggles} hidden={hidden} onChange={setHidden} />
      </Stack>
      {progress && <ReplanChips progress={progress} />}
      <FleetPlanChart
        plan={result.data}
        reference={reference.data}
        nowMs={nowMs}
        window={window}
        tickMinutes={tickMinutes}
        signals={signals}
        hiddenSignals={hidden}
        highlights={selection && window ? sliceRanges(selection, window.tMin, window.tMax) : []}
        onCursorRange={onSelect ? hourRange(onSelect) : undefined}
        height={height}
      />
      <Typography variant="caption" color="text.secondary">
        Dashed: the plan as of just before {what} at {localHhmm(changedMs)}, and the signals it was made
        with. Solid: the plan now and its signals. Totals over the hours both plans cover. Forecast
        changes move plans too, not only the signal.
      </Typography>
    </Stack>
  );
}
