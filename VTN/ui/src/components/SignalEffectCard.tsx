import { useMemo, useState } from "react";
import { Paper, Stack, TextField, Typography } from "@mui/material";
import { useEvents } from "../api/hooks";
import type { VtnEvent } from "../api/types";
import { localStamp } from "@lab/ui/localTime";
import { PlanComparison } from "./PlanComparison";
import { SignalEffectTable } from "./SignalEffectTable";
import { fleetChartWindow, type ChartWindow } from "./fleetChartWindow";

/**
 * What one published signal did: the fleet's plan before and after it (`PlanComparison`) and the
 * per-VEN effect (`SignalEffectTable`). "Before" is the plan each VEN had just before the event was
 * created. The workbench shows it for the signal it last published; the Steering page for any event
 * the operator picks (`SignalEffectPicker`). Given the page's `window`, its charts and hour table
 * draw that window and its ticks, so they line up with every other chart on the page.
 */
export function SignalEffectCard({
  event,
  nowMs,
  testId,
  window,
}: {
  event: VtnEvent & { id: string; createdDateTime: string };
  nowMs: number;
  testId: string;
  window?: ChartWindow;
}) {
  const span = window ? fleetChartWindow(nowMs, window.backMinutes, window.aheadMinutes) : undefined;
  return (
    <Paper sx={{ p: 2 }} data-testid={testId}>
      <Typography variant="h6" gutterBottom>
        What the fleet planned: before and after “{event.eventName}”
      </Typography>
      <PlanComparison
        changedAt={event.createdDateTime}
        eventId={event.id}
        targets={event.targets ?? []}
        nowMs={nowMs}
        window={span}
        tickMinutes={window?.tickMinutes}
      />
      <SignalEffectTable
        eventId={event.id}
        since={event.createdDateTime}
        nowMs={nowMs}
        window={span}
        tickMinutes={window?.tickMinutes}
      />
    </Paper>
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
export function SignalEffectPicker({ nowMs, window }: { nowMs: number; window?: ChartWindow }) {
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
      {chosen && <SignalEffectCard event={chosen} nowMs={nowMs} testId="signal-effect-card" window={window} />}
    </Stack>
  );
}
