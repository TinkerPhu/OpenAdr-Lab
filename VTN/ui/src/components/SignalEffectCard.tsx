import { useMemo, useState } from "react";
import { Stack, TextField, Typography } from "@mui/material";
import { useEvents } from "../api/hooks";
import type { VtnEvent } from "../api/types";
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
 * What one published signal did: the fleet's plan before and after it, with the signals each was
 * made with (`PlanComparison`), and, always shown, what each VEN changed per hour and asset
 * (`SignalEffectTable`). "Before" is the plan each VEN had just before the event was created. Given
 * the page's `window`, its charts and hour table draw that window and its ticks, so they line up
 * with every other chart on the page; given the page's selection, they shade and select its time.
 */
export function SignalEffectCard({
  event,
  nowMs,
  testId,
  window,
  vens = [],
  selection,
  onSelect,
  onPickVen,
}: {
  event: VtnEvent & { id: string; createdDateTime: string };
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
        Fleet plan: before “{event.eventName}” ({localStamp(event.createdDateTime)}) against now
      </Typography>
      <PlanComparison
        changedAt={event.createdDateTime}
        eventId={event.id}
        targets={event.targets ?? []}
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
        eventId={event.id}
        since={event.createdDateTime}
        window={span}
        selection={selection}
        onSelect={onSelect}
        chosenVens={vens}
        onPickVen={onPickVen}
      />
    </Stack>
  );
}

/** How old the newest event may be for the picker to open on it. */
const RECENT_MS = 24 * 3600_000;

type DatedEvent = VtnEvent & { id: string; createdDateTime: string };

/** Every event on the VTN that has an id and a creation time, newest first. */
export function eventsNewestFirst(events: VtnEvent[]): DatedEvent[] {
  return events
    .filter((e): e is DatedEvent => !!e.id && !!e.createdDateTime)
    .sort((a, b) => Date.parse(b.createdDateTime) - Date.parse(a.createdDateTime));
}

/** Pick any event on the VTN, newest first, and see what it did (`SignalEffectCard`). */
export function SignalEffectPicker({
  nowMs,
  window,
  vens,
  selection,
  onSelect,
  onPickVen,
}: { nowMs: number; window?: ChartWindow; vens?: string[] } & Selection & PickVen) {
  const events = useEvents();
  const all = useMemo(() => eventsNewestFirst(events.data ?? []), [events.data]);
  const [picked, setPicked] = useState("");
  // Until one is picked: the newest event of the last day, usually the one just published.
  const newest = all[0];
  const recent = newest && nowMs - Date.parse(newest.createdDateTime) <= RECENT_MS ? newest.id : "";
  const chosenId = picked || recent;
  const chosen = all.find((e) => e.id === chosenId);
  return (
    <Stack spacing={2} data-testid="signal-effect-picker">
      <TextField
        select
        SelectProps={{ native: true }}
        size="small"
        label="See the effect of"
        value={chosenId}
        onChange={(e) => setPicked(e.target.value)}
        inputProps={{ "data-testid": "signal-effect-event-select" }}
        sx={{ maxWidth: 480 }}
        InputLabelProps={{ shrink: true }}
      >
        <option value="" disabled>
          {all.length === 0 ? "no events on the VTN" : "choose an event"}
        </option>
        {all.map((e) => (
          <option key={e.id} value={e.id}>
            {e.eventName ?? e.id} (created {localStamp(e.createdDateTime)})
          </option>
        ))}
      </TextField>
      {chosen && (
        <SignalEffectCard
          event={chosen}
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
