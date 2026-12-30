import { useEffect, useMemo, useState } from "react";
import { Alert, Button, Paper, Stack, TextField, Typography } from "@mui/material";
import {
  useEventPattern,
  useEvents,
  usePrograms,
  useFleetHistory,
  useFleetPower,
  useAssumedTariffs,
  useFleetSignals,
  useSignalPreview,
  useSignalRegistry,
} from "../api/hooks";
import type { PatternInterval, VtnEvent } from "../api/types";
import { Customized } from "recharts";
import { DraftEditLayer } from "./DraftEditLayer";
import { fleetChartWindow, type ChartWindow } from "./fleetChartWindow";
import { FleetPowerChart } from "./FleetPowerChart";
import { FleetSignalChart } from "./FleetSignalChart";
import { OperatorToolbar } from "./OperatorToolbar";
import { SignalEffectCard } from "./SignalEffectCard";
import { PublishDialog } from "./PublishDialog";
import { RecurrenceControl } from "./RecurrenceControl";
import { TariffGrid } from "./TariffGrid";
import { crossesUtcOffsetChange } from "../utils/recurrence";
import { useDebouncedValue } from "../utils/useDebouncedValue";
import {
  copyOfEvent,
  eventPayloadTypes,
  newDraft,
  withPatternHours,
  replacedPriorities,
  toEventInput,
  validateDraft,
  type SignalDraft,
} from "../utils/signalDraft";
import { TARIFF_KIND, type SignalKind } from "../utils/signalKinds";
import type { Audience } from "../utils/useSteeringScope";
import { localHhmm, localStamp } from "@lab/ui/localTime";

/** The Tariff page's window: 6 h of history and the day ahead the tariff is about to shape. */
const TARIFF_PAGE_WINDOW: ChartWindow = { backMinutes: 360, aheadMinutes: 1080, tickMinutes: 180 };
const POWER_STEP_SECONDS = 300;
const PREVIEW_DEBOUNCE_MS = 150;
/** How long after a publish the before/after comparison is offered. */
const COMPARE_WITHIN_MS = 24 * 3_600_000;

/** The clock, refreshed each minute, so a query keyed on it does not refetch on every render. */
function useMinuteClock(): number {
  const [now, setNow] = useState(() => Math.floor(Date.now() / 60_000) * 60_000);
  useEffect(() => {
    const id = setInterval(() => setNow(Math.floor(Date.now() / 60_000) * 60_000), 60_000);
    return () => clearInterval(id);
  }, []);
  return now;
}


/** The next full UTC hour after `nowMs`: where a new draft starts. */
const nextHourIso = (nowMs: number) => new Date(Math.ceil((nowMs + 1) / 3_600_000) * 3_600_000).toISOString();

/**
 * The signal workbench for one kind of signal (a tariff, or the site limits): pick the event whose
 * series you want to change, or start a new one, edit the draft in the grid, watch it against the
 * live signals (and, for a tariff, the fleet's power) on one time axis, and publish it as a new
 * event.
 *
 * It owns no signal knowledge. Which payload types it edits, their chart and how their values hold
 * come from the kind (`signalKinds`), units from the registry (`useSignalRegistry`), timing and
 * repetition from the BFF's preview, validation and the event body from `signalDraft`. The Tariff
 * page renders it for the tariff, the Steering page for the tariff and for the limits.
 *
 * Whom it publishes to is the page's scope (`audience`): a new draft and a copied event both go
 * to the scope's targets, and the publish dialog says so, and says when a copy's original went
 * elsewhere.
 */
export function SignalWorkbench({
  kind = TARIFF_KIND,
  idPrefix = kind.id,
  window = TARIFF_PAGE_WINDOW,
  newDraftHours = 24,
  audience,
}: {
  kind?: SignalKind;
  /** Prefix of every test id, so two workbenches on one page are told apart. */
  idPrefix?: string;
  /**
   * The charts' window. With no history (the Steering cockpit) the fleet power chart, which only
   * has the past to draw, is left out.
   */
  window?: ChartWindow;
  /** Rows of a new draft, hour by hour from the next hour: the next day unless told otherwise. */
  newDraftHours?: number;
  /** Whom a published event reaches (`useSteeringScope`); absent: the draft's own targets. */
  audience?: Audience;
}) {
  const { backMinutes, aheadMinutes, tickMinutes } = window;
  const registryQuery = useSignalRegistry();
  const eventsQuery = useEvents();
  const programsQuery = usePrograms();
  const loadPattern = useEventPattern();
  const nowMs = useMinuteClock();

  const [loaded, setLoaded] = useState<{ event: VtnEvent; pattern: PatternInterval[] } | null>(null);
  const [edited, setDraft] = useState<SignalDraft | null>(null);
  // What goes out (preview and publish) carries the page's scope as its targets. Keyed on the
  // targets' content: the page builds a new array on every render.
  const targetsKey = audience ? audience.targets.join("\n") : null;
  const draft = useMemo(
    () =>
      edited && targetsKey !== null
        ? { ...edited, targets: targetsKey === "" ? [] : targetsKey.split("\n") }
        : edited,
    [edited, targetsKey],
  );
  /** Where a loaded event's pattern began, when the draft was moved forward to start now. */
  const [movedFrom, setMovedFrom] = useState<string | null>(null);
  const [publishOpen, setPublishOpen] = useState(false);
  const [publishedAt, setPublishedAt] = useState<number | null>(null);

  const registry = registryQuery.data;
  const events = useMemo(() => eventsQuery.data ?? [], [eventsQuery.data]);

  const editable = useMemo(
    () =>
      registry
        ? events.filter((e) => {
            const types = eventPayloadTypes(e.intervals);
            return (
              types.length > 0 && types.every((t) => t in registry && kind.types.includes(t))
            );
          })
        : [],
    [events, registry, kind],
  );

  const { tMin, tMax } = fleetChartWindow(nowMs, backMinutes, aheadMinutes);
  const issues = useMemo(
    () => (draft && registry ? validateDraft(draft, registry) : []),
    [draft, registry],
  );

  // The preview is asked for only while the draft is publishable: a half-typed cell has no
  // event to expand, and the last good preview stays on screen meanwhile.
  const wantedPreview = useMemo(
    () => (draft && registry && issues.length === 0 ? toEventInput(draft, registry, []) : null),
    [draft, registry, issues],
  );
  // Debounced: a drag changes the draft on every pointer move, and each distinct body is a request.
  const previewEvent = useDebouncedValue(wantedPreview, PREVIEW_DEBOUNCE_MS);
  const preview = useSignalPreview(
    previewEvent,
    new Date(tMin).toISOString(),
    new Date(tMax).toISOString(),
  );
  const draftBands = useMemo(
    () => (preview.data?.bands ?? []).filter((b) => b.value !== null),
    [preview.data],
  );

  const signals = useFleetSignals(backMinutes, aheadMinutes);
  const assumedTariffs = useAssumedTariffs(kind.assumedKeys ? aheadMinutes : 0);
  const history = useFleetHistory(backMinutes, POWER_STEP_SECONDS);
  const live = useFleetPower();

  const dstNote = useMemo(() => crossesUtcOffsetChange(tMin, tMax), [tMin, tMax]);

  function selectEvent(id: string) {
    const event = editable.find((e) => e.id === id);
    if (!event || !registry) return;
    loadPattern.mutate(event, {
      onSuccess: (pattern) => {
        setLoaded({ event, pattern });
        const copy = copyOfEvent(event, pattern, registry, nowMs);
        setDraft(copy.draft);
        setMovedFrom(copy.movedFrom);
        setPublishedAt(null);
      },
    });
  }

  /** A first series of this kind: empty rows from the next hour, in the first program. */
  function startNew() {
    if (!registry) return;
    const types = kind.types.filter((t) => t in registry);
    if (types.length === 0) return;
    const programID = programsQuery.data?.[0]?.id ?? "";
    setLoaded(null);
    setMovedFrom(null);
    setDraft(newDraft(types, nextHourIso(nowMs), newDraftHours, registry, programID));
    setPublishedAt(null);
  }

  const replaced = useMemo(
    () => (draft ? replacedPriorities(events, draft.types) : []),
    [draft, events],
  );

  // The tariff this editor last published, found from the VTN rather than remembered: the newest
  // event carrying one of the draft's signals, created in the last day. The comparison it feeds
  // is therefore the same after a reload, on another device, or from another session.
  const lastPublished = useMemo(() => {
    if (!draft) return undefined;
    return events
      .filter((e) => {
        const age = nowMs - Date.parse(e.createdDateTime ?? "");
        return (
          age >= 0 &&
          age <= COMPARE_WITHIN_MS &&
          eventPayloadTypes(e.intervals).some((t) => draft.types.includes(t))
        );
      })
      .sort((a, b) => Date.parse(b.createdDateTime!) - Date.parse(a.createdDateTime!))[0];
  }, [draft, events, nowMs]);

  const patternStart = draft?.intervals[0] ? new Date(draft.intervals[0].start) : null;
  const patternEnd = draft?.intervals.length
    ? new Date(draft.intervals[draft.intervals.length - 1].end)
    : null;
  // The pattern's length is what a repetition shifts by: 24 for a daily tariff.
  const patternHours =
    patternStart && patternEnd ? Math.round((patternEnd.getTime() - patternStart.getTime()) / 3_600_000) : 0;

  return (
    <Stack spacing={2} data-testid={`${idPrefix}-workbench`}>
      {registryQuery.isError && (
        <Alert severity="error" data-testid={`${idPrefix}-registry-error`}>
          The signal registry could not be read from the BFF, so no signal can be edited.
        </Alert>
      )}

      <Paper sx={{ p: 2 }}>
        <Stack direction="row" spacing={2} alignItems="center">
          <TextField
            select
            SelectProps={{ native: true }}
            size="small"
            label="Copy an event"
            value={loaded?.event.id ?? ""}
            onChange={(e) => selectEvent(e.target.value)}
            inputProps={{ "data-testid": `${idPrefix}-event-select` }}
            sx={{ minWidth: 320 }}
            InputLabelProps={{ shrink: true }}
          >
            <option value="" disabled>
              {editable.length === 0 ? `no ${kind.id} events on the VTN` : "choose an event"}
            </option>
            {editable.map((e) => (
              <option key={e.id} value={e.id}>
                {e.eventName} (priority {e.priority ?? "none"})
              </option>
            ))}
          </TextField>
          <Button
            variant="outlined"
            size="small"
            onClick={startNew}
            disabled={!registry}
            data-testid={`${idPrefix}-new-draft`}
          >
            New {kind.id}
          </Button>
          {loadPattern.isError && (
            <Alert severity="error" data-testid={`${idPrefix}-load-error`}>
              That event could not be read as a series.
            </Alert>
          )}
        </Stack>
      </Paper>

      {draft && registry && patternStart && patternEnd && (
        <>
          <Paper sx={{ p: 2 }} data-testid={`${idPrefix}-chart-card`}>
            <Stack direction="row" spacing={2} alignItems="center" mb={1}>
              <Typography variant="h6">{kind.workbenchTitle}</Typography>
              <Typography variant="caption" color="text.secondary">
                solid = draft, dashed = live
              </Typography>
            </Stack>
            {movedFrom && patternStart && (
              <Alert severity="info" data-testid={`${idPrefix}-moved-to-now`}>
                The event&apos;s pattern began {localStamp(movedFrom)}; the draft
                starts in the current occurrence, {localStamp(patternStart.getTime())}, so the repetition
                covers this window. The stored event is unchanged.
              </Alert>
            )}
            {preview.data?.truncated && (
              <Alert severity="warning" data-testid={`${idPrefix}-preview-truncated`}>
                Receivers expand at most {preview.data.maxLoopedIntervals} intervals, so the
                repetition stops before the end of this window.
              </Alert>
            )}
            <FleetSignalChart
              kind={kind}
              signals={signals.data}
              assumed={assumedTariffs.data}
              loading={signals.isLoading || assumedTariffs.isLoading}
              windowMinutes={backMinutes}
              aheadMinutes={aheadMinutes}
              tickMinutes={tickMinutes}
              nowMs={nowMs}
              draftBands={draftBands}
              overlay={
                <Customized
                  component={DraftEditLayer}
                  axisId={kind.axis.id}
                  draft={draft}
                  registry={registry}
                  bands={draftBands}
                  onChange={setDraft}
                />
              }
            />
            {backMinutes > 0 && (
              <Typography variant="subtitle2" color="text.secondary" sx={{ mt: 1 }}>
                Fleet power
              </Typography>
            )}
            {backMinutes > 0 && history.data && (
              <FleetPowerChart
                history={history.data}
                windowMinutes={backMinutes}
                aheadMinutes={aheadMinutes}
                tickMinutes={tickMinutes}
                nowMs={nowMs}
                reportingVens={live.data?.fleet.contributingVens ?? 0}
              />
            )}
            {publishedAt !== null && (
              <Alert severity="success" sx={{ mt: 1 }} data-testid={`${idPrefix}-published-note`}>
                Published at {localHhmm(publishedAt)}. The VENs pick it up at
                their next poll and replan; {backMinutes > 0 ? "the fleet power above shows" : "the plan comparison below shows"} the response as it arrives.
              </Alert>
            )}
          </Paper>

          {lastPublished?.createdDateTime && lastPublished.id && (
            <SignalEffectCard
              event={{ ...lastPublished, id: lastPublished.id, createdDateTime: lastPublished.createdDateTime }}
              nowMs={nowMs}
              testId={`${idPrefix}-comparison-card`}
              window={window}
            />
          )}

          <Paper sx={{ p: 2 }}>
            <Stack spacing={2}>
              <Stack direction="row" spacing={2} alignItems="flex-start">
                <TextField
                  size="small"
                  label="Event name"
                  value={draft.eventName}
                  onChange={(e) => setDraft({ ...draft, eventName: e.target.value })}
                  inputProps={{ "data-testid": `${idPrefix}-event-name` }}
                />
                <TextField
                  size="small"
                  type="number"
                  label="Pattern (hours)"
                  value={patternHours}
                  onChange={(e) => {
                    const h = Number(e.target.value);
                    if (Number.isInteger(h) && h >= 1 && h <= 168) setDraft(withPatternHours(draft, h));
                  }}
                  inputProps={{ min: 1, max: 168, step: 1, "data-testid": `${idPrefix}-pattern-hours` }}
                  helperText={draft.recurrence.kind === "once" ? undefined : `a repetition shifts by ${patternHours} h`}
                  sx={{ width: 140 }}
                />
                <RecurrenceControl
                  recurrence={draft.recurrence}
                  patternStart={patternStart}
                  patternEnd={patternEnd}
                  dstNote={dstNote}
                  onChange={(recurrence) => setDraft({ ...draft, recurrence })}
                />
              </Stack>

              {issues.length > 0 && (
                <Alert severity="warning" data-testid={`${idPrefix}-issues`}>
                  {issues.slice(0, 3).map((i, n) => (
                    <div key={n}>{i.message}</div>
                  ))}
                  {issues.length > 3 && <div>… and {issues.length - 3} more</div>}
                </Alert>
              )}

              <OperatorToolbar draft={draft} registry={registry} onChange={setDraft} />

              <TariffGrid draft={draft} registry={registry} issues={issues} onChange={setDraft} />

              <Stack direction="row" spacing={1}>
                <Button
                  variant="contained"
                  disabled={issues.length > 0}
                  onClick={() => setPublishOpen(true)}
                  data-testid={`${idPrefix}-publish-btn`}
                >
                  Publish…
                </Button>
                <Button
                  onClick={() =>
                    loaded ? setDraft(copyOfEvent(loaded.event, loaded.pattern, registry, nowMs).draft) : startNew()
                  }
                  data-testid={`${idPrefix}-discard-btn`}
                >
                  Discard changes
                </Button>
              </Stack>
            </Stack>
          </Paper>

          <PublishDialog
            open={publishOpen}
            draft={draft}
            registry={registry}
            replacedPriorities={replaced}
            audienceLabel={audience?.label}
            copiedFrom={loaded?.event}
            onClose={() => setPublishOpen(false)}
            onPublished={() => setPublishedAt(Date.now())}
          />
        </>
      )}
    </Stack>
  );
}
