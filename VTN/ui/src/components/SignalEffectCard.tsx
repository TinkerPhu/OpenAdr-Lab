import { useMemo, useState } from "react";
import { Stack, TextField, Typography } from "@mui/material";
import { useEvents, useFleetPower } from "../api/hooks";
import { planChanges, type NamedPlanChange } from "../utils/planChange";
import { CELL_CHART_HEIGHT_TALL } from "@lab/ui/chartLayout";
import { localStamp } from "@lab/ui/localTime";
import { PlanComparison } from "./PlanComparison";
import { SignalEffectTable } from "./SignalEffectTable";
import { fleetChartWindow, type ChartWindow } from "./fleetChartWindow";
import type { SelectMode, Slices } from "../utils/dayPattern";

/** The page's selection, shared by every chart and hour table of the card. */
type Selection = { selection?: Slices; onSelect?: (slices: number[], mode: SelectMode) => void };
/** A click on a VEN in the per-VEN table: show only that VEN on the page. */
type PickVen = { onPickVen?: (ven: string) => void };

/**
 * What one change did (a published signal or an objective switch, `PlanChange`): the fleet's plan
 * before and after it, with the signals each was made with (`PlanComparison`), and, always shown,
 * what each VEN changed per hour and asset (`SignalEffectTable`). "Before" is the plan each VEN had
 * just before the change. Given the page's `window`, its charts and hour table draw that window and
 * its ticks, so they line up with every other chart on the page; given the page's selection, they
 * shade and select its time.
 */
export function SignalEffectCard({
  change,
  nowMs,
  testId,
  window,
  vens = [],
  selection,
  onSelect,
  onPickVen,
}: {
  change: NamedPlanChange;
  nowMs: number;
  testId: string;
  window?: ChartWindow;
  /** The chosen VEN names, whose signals the plan chart draws (empty: every VEN). */
  vens?: string[];
} & Selection &
  PickVen) {
  const span = window ? fleetChartWindow(nowMs, window.backMinutes, window.aheadMinutes) : undefined;
  return (
    <Stack spacing={1} data-testid={testId}>
      <Typography variant="h6">
        Fleet plan: before “{change.name}” ({localStamp(change.since)}) against now
      </Typography>
      <PlanComparison
        changedAt={change.since}
        what={change.eventId ? undefined : "the objective switch"}
        eventId={change.eventId}
        targets={change.vens}
        vens={vens}
        nowMs={nowMs}
        window={span}
        tickMinutes={window?.tickMinutes}
        selection={selection}
        onSelect={onSelect}
        height={CELL_CHART_HEIGHT_TALL}
      />
      <Typography variant="subtitle1">What each VEN changed (its plan before against its plan now)</Typography>
      <SignalEffectTable
        change={change}
        window={span}
        selection={selection}
        onSelect={onSelect}
        chosenVens={vens}
        onPickVen={onPickVen}
      />
    </Stack>
  );
}

/** How old the newest change may be for the picker to open on it. */
const RECENT_MS = 24 * 3600_000;

/**
 * Pick any event on the VTN, or the newest objective switch, newest first, and see what it did
 * (`SignalEffectCard`). Until one is picked it opens on the newest change of the last day, so a
 * publish and an objective switch each start the bar over against the plan just before them.
 */
export function SignalEffectPicker({
  nowMs,
  window,
  vens,
  selection,
  onSelect,
  onPickVen,
}: { nowMs: number; window?: ChartWindow; vens?: string[] } & Selection & PickVen) {
  const events = useEvents();
  const live = useFleetPower();
  const all = useMemo(() => planChanges(events.data ?? [], live.data?.vens ?? []), [events.data, live.data]);
  const [picked, setPicked] = useState("");
  const newest = all[0];
  const recent = newest && nowMs - Date.parse(newest.since) <= RECENT_MS ? newest.key : "";
  const chosenKey = picked || recent;
  const chosen = all.find((c) => c.key === chosenKey);
  return (
    <Stack spacing={2} data-testid="signal-effect-picker">
      <TextField
        select
        SelectProps={{ native: true }}
        size="small"
        label="See the effect of"
        value={chosenKey}
        onChange={(e) => setPicked(e.target.value)}
        inputProps={{ "data-testid": "signal-effect-event-select" }}
        sx={{ maxWidth: 480 }}
        InputLabelProps={{ shrink: true }}
      >
        <option value="" disabled>
          {all.length === 0 ? "no events on the VTN" : "choose an event"}
        </option>
        {all.map((c) => (
          <option key={c.key} value={c.key}>
            {c.name} ({c.eventId ? "created" : "began"} {localStamp(c.since)})
          </option>
        ))}
      </TextField>
      {chosen && (
        <SignalEffectCard
          change={chosen}
          nowMs={nowMs}
          testId="signal-effect-card"
          window={window}
          vens={vens}
          selection={selection}
          onSelect={onSelect}
          onPickVen={onPickVen}
        />
      )}
    </Stack>
  );
}
