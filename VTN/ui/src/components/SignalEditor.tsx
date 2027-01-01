import { useEffect, useMemo, useState } from "react";
import {
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  IconButton,
  List,
  ListItemButton,
  ListItemText,
  Menu,
  MenuItem,
  Stack,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from "@mui/material";
import { Customized } from "recharts";
import {
  useEvents,
  usePrograms,
  useSaveSteeringDraft,
  useDeleteSteeringDraft,
  useSignalPreview,
  useSignalRegistry,
  useSteeringDrafts,
  useSteeringPublish,
  useSteeringReplaced,
} from "../api/hooks";
import type { FleetSignals, SteeringPublished } from "../api/types";
import { DraftEditLayer, type DraftDrag } from "./DraftEditLayer";
import { fleetChartWindow, type ChartWindow } from "./fleetChartWindow";
import { FleetSignalChart } from "./FleetSignalChart";
import { PatternRows } from "./PatternRows";
import { CellOperations } from "./CellOperations";
import {
  dayPattern,
  intervalStartMs,
  patternMinutes,
  PATTERN_MINUTES,
  rotateToNow,
  rowsInSlices,
  sliceRanges,
  slicesOf,
  slicesOfRows,
  withPatternMinutes,
  type SelectMode,
  type Slices,
} from "../utils/dayPattern";
import { inForceGroups, inForcePatternValue, type InForce } from "../utils/currentSignals";
import { replacedPriorities, toEventInput, validateDraft, type DraftIssue, type SignalDraft } from "../utils/signalDraft";
import type { SignalKind } from "../utils/signalKinds";
import type { SignalRegistry } from "../utils/signalRegistry";
import type { Audience } from "../utils/useSteeringScope";
import { useDebouncedValue } from "../utils/useDebouncedValue";
import { localOffsetLabel, localStamp } from "@lab/ui/localTime";

const PREVIEW_DEBOUNCE_MS = 150;

/** Why Publish is disabled, in a few words, from the draft's problems (each is also on its cell). */
export function publishBlock(issues: DraftIssue[]): string | null {
  if (issues.length === 0) return null;
  const empty = issues.filter((i) => i.code === "value").length;
  const range = issues.filter((i) => i.code === "range").length;
  const parts = [
    empty > 0 ? `${empty} empty cell${empty === 1 ? "" : "s"}` : null,
    range > 0 ? `${range} value${range === 1 ? "" : "s"} out of range` : null,
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(", ") : issues[0].message;
}

/** The registry with the kind's types on the step the operator chose. */
function onStep(registry: SignalRegistry, kind: SignalKind, step: number): SignalRegistry {
  return Object.fromEntries(
    Object.entries(registry).map(([t, e]) => [t, kind.types.includes(t) ? { ...e, step } : e]),
  );
}

/** The pattern an entry of "Load current…" gives, from the interval holding now. */
export function patternOf(g: InForce | undefined, types: string[], kind: SignalKind, nowMs: number, minutes: number, programID: string): SignalDraft {
  return dayPattern(types, nowMs, minutes, (type, at) => (g ? inForcePatternValue(g, type, at, kind) : null), programID);
}

/**
 * The Steering page's one editor for one kind of signal (a tariff, or the site limits): a 24-hour
 * pattern that repeats every day (`dayPattern`), drawn twice on the page's 48-hour chart and held
 * once in the two rows under it, from now. Drag a value on the chart or type it in a row; both edit
 * the same draft, and the page's selection of time follows the edit.
 *
 * Publish replaces: the BFF publishes the pattern from the interval holding now and removes the
 * active events of the same kind that reach only the chosen VENs (`/api/steering/publish`). The
 * dialog names them first, and how far ahead receivers read it today (2000 intervals from now).
 *
 * The draft is the page's (so a published tile can load into it); this card owns its editing.
 */
export function SignalEditor({
  kind,
  idPrefix,
  audience,
  vens,
  nowMs,
  window,
  draft,
  onDraft,
  publishedId,
  selection,
  onSelect,
  signals,
  planned,
  onPublished,
}: {
  kind: SignalKind;
  idPrefix: string;
  audience: Audience;
  /** The chosen VEN names; empty is the whole fleet. */
  vens: string[];
  nowMs: number;
  window: ChartWindow;
  draft: SignalDraft | null;
  onDraft: (draft: SignalDraft) => void;
  /** The published entry the draft was loaded from, unedited; Save as names its tile too. */
  publishedId?: number;
  selection: Slices;
  onSelect: (slices: number[], mode: SelectMode) => void;
  /** What the VTN announces over the window (`useFleetSignals`). */
  signals?: FleetSignals;
  /** What the VENs plan with (`usePlannedSignals`). */
  planned?: FleetSignals;
  onPublished?: (result: SteeringPublished) => void;
}) {
  const registryQuery = useSignalRegistry();
  const programs = usePrograms();
  const events = useEvents();
  const [step, setStep] = useState(kind.stepChoices[0]);
  const [reveal, setReveal] = useState<number | null>(null);
  const [choose, setChoose] = useState<InForce[] | null>(null);
  const [publishOpen, setPublishOpen] = useState(false);
  const [lastResult, setLastResult] = useState<SteeringPublished | null>(null);

  const registry = useMemo(
    () => (registryQuery.data ? onStep(registryQuery.data, kind, step) : undefined),
    [registryQuery.data, kind, step],
  );
  const types = useMemo(() => (registry ? kind.types.filter((t) => t in registry) : []), [registry, kind]);
  const programID = programs.data?.[0]?.id ?? "";
  const { tMin, tMax } = fleetChartWindow(nowMs, window.backMinutes, window.aheadMinutes);
  const groups = useMemo(() => inForceGroups(signals, planned, vens, nowMs, kind), [signals, planned, vens, nowMs, kind]);

  // The rows start at now and move with it; an edit stores the moved pattern.
  const shown = useMemo(() => (draft ? rotateToNow(draft, nowMs) : null), [draft, nowMs]);
  const minutes = shown ? patternMinutes(shown) : 60;

  // Opens on what the largest group of the chosen VENs has in force, once it is known.
  useEffect(() => {
    if (draft || !registry || types.length === 0 || (!signals && !planned)) return;
    onDraft(patternOf(groups[0], types, kind, nowMs, 60, programID));
  }, [draft, registry, types, signals, planned, groups, kind, nowMs, programID, onDraft]);

  const issues = useMemo(() => (shown && registry ? validateDraft(shown, registry) : []), [shown, registry]);
  // The program is the page's, read when the event is built: a draft built before the programs
  // loaded, or saved under an older program, must not carry its stale id onto the wire.
  const target = useMemo(
    () =>
      shown
        ? { ...shown, programID: programID || shown.programID, targets: audience.targets, eventName: shown.eventName || `${kind.id} ${localStamp(nowMs)}` }
        : null,
    [shown, programID, audience.targets, kind.id, nowMs],
  );
  const competing = useMemo(() => (shown ? replacedPriorities(events.data ?? [], shown.types) : []), [events.data, shown]);
  const wanted = useMemo(
    () => (target && registry && issues.length === 0 ? toEventInput(target, registry, competing) : null),
    [target, registry, issues, competing],
  );
  const previewEvent = useDebouncedValue(wanted, PREVIEW_DEBOUNCE_MS);
  const preview = useSignalPreview(previewEvent, new Date(tMin).toISOString(), new Date(tMax).toISOString());
  const draftBands = useMemo(() => (preview.data?.bands ?? []).filter((b) => b.value !== null), [preview.data]);

  // Held here, not in the layer: the chart rebuilds the layer when a band is added in front of it.
  const [drag, setDrag] = useState<DraftDrag | null>(null);
  const block = publishBlock(issues);
  const edit = (next: SignalDraft) => onDraft(next);

  function loadCurrent() {
    if (!registry) return;
    if (groups.length > 1) setChoose(groups);
    else onDraft({ ...patternOf(groups[0], types, kind, nowMs, minutes, programID), eventName: shown?.eventName ?? "" });
  }

  return (
    <Stack spacing={1} data-testid={`${idPrefix}-editor`}>
      <Stack direction="row" spacing={1} alignItems="center" flexWrap="wrap" useFlexGap>
        <Button size="small" variant="outlined" onClick={loadCurrent} disabled={!registry} data-testid={`${idPrefix}-load-current`}>
          Load current…
        </Button>
        {shown && <SavedDrafts kind={kind} idPrefix={idPrefix} draft={shown} publishedId={publishedId} nowMs={nowMs} onLoad={onDraft} />}
        <TextField
          size="small"
          label="Event name"
          value={shown?.eventName ?? ""}
          placeholder={`${kind.id} ${localStamp(nowMs)}`}
          onChange={(e) => shown && edit({ ...shown, eventName: e.target.value })}
          inputProps={{ "data-testid": `${idPrefix}-event-name` }}
          InputLabelProps={{ shrink: true }}
          sx={{ width: 220 }}
        />
        <ToggleButtonGroup
          exclusive
          size="small"
          value={minutes}
          onChange={(_, m: number | null) => m && shown && onDraft(withPatternMinutes(shown, m, nowMs))}
          data-testid={`${idPrefix}-interval`}
        >
          {PATTERN_MINUTES.map((m) => (
            <ToggleButton key={m} value={m} data-testid={`${idPrefix}-interval-${m}`}>
              {m} min
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
        {kind.stepChoices.length > 1 && (
          <ToggleButtonGroup exclusive size="small" value={step} onChange={(_, s: number | null) => s && setStep(s)} data-testid={`${idPrefix}-step`}>
            {kind.stepChoices.map((s) => (
              <ToggleButton key={s} value={s} data-testid={`${idPrefix}-step-${s}`}>
                step {s}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
        )}
        <span style={{ flex: 1 }} />
        <Typography variant="caption" color={block ? "error" : "text.secondary"} data-testid={`${idPrefix}-publish-block`}>
          {block ?? ""}
        </Typography>
        <Button
          variant="contained"
          disabled={!!block || !wanted}
          title={block ?? undefined}
          onClick={() => setPublishOpen(true)}
          data-testid={`${idPrefix}-publish-btn`}
        >
          Publish…
        </Button>
      </Stack>

      {shown && registry && (
        <>
          <FleetSignalChart
            kind={kind}
            signals={signals}
            assumed={planned}
            windowMinutes={window.backMinutes}
            aheadMinutes={window.aheadMinutes}
            tickMinutes={window.tickMinutes}
            nowMs={nowMs}
            draftBands={draftBands}
            envelopeVens={kind.holds === "within-band" ? vens : undefined}
            highlights={sliceRanges(selection, tMin, tMax)}
            onCursorRange={(from, to, keys) =>
              onSelect(
                slicesOf(intervalStartMs(from, minutes), intervalStartMs(to, minutes) + minutes * 60_000),
                keys.ctrlKey ? "toggle" : keys.shiftKey ? "add" : "replace",
              )
            }
            overlay={
              <Customized
                component={DraftEditLayer}
                axisId={kind.axis.id}
                draft={shown}
                registry={registry}
                bands={draftBands}
                onChange={edit}
                drag={drag}
                onDrag={setDrag}
                onRowTouched={(row: number, mode: SelectMode) => {
                  onSelect(slicesOfRows(shown, [row]), mode);
                  setReveal(row);
                }}
              />
            }
          />
          <Typography variant="caption" color="text.secondary">
            Local time ({localOffsetLabel(nowMs)}). A 24 h pattern that repeats every day: the chart shows
            it over the next 48 h (solid), the rows hold it once, from now. Dashed: what is in force now;
            dotted: what the VENs plan with. Publishing replaces the {kind.id} in force for the chosen VENs.
          </Typography>
          <PatternRows
            draft={shown}
            entries={registry}
            issues={issues}
            onChange={edit}
            selection={selection}
            onSelect={onSelect}
            revealRow={reveal}
            idPrefix={idPrefix}
          />
          <CellOperations draft={shown} entries={registry} rows={rowsInSlices(shown, selection)} onChange={edit} idPrefix={idPrefix} />
          {lastResult && <PublishedNote result={lastResult} idPrefix={idPrefix} />}
        </>
      )}

      {choose && (
        <Dialog open onClose={() => setChoose(null)} maxWidth="sm" fullWidth>
          <DialogTitle>Load current: the chosen VENs have {choose.length} different {kind.id}s in force</DialogTitle>
          <List dense>
            {choose.map((g) => (
              <ListItemButton
                key={g.key}
                data-testid={`${idPrefix}-load-${g.vens[0]}`}
                onClick={() => {
                  onDraft({ ...patternOf(g, types, kind, nowMs, minutes, programID), eventName: shown?.eventName ?? "" });
                  setChoose(null);
                }}
              >
                <ListItemText primary={g.label} secondary={`${g.vens.length} VENs: ${g.vens.join(", ")}`} />
              </ListItemButton>
            ))}
          </List>
          <DialogActions>
            <Button onClick={() => setChoose(null)}>Cancel</Button>
          </DialogActions>
        </Dialog>
      )}

      {publishOpen && wanted && shown && (
        <PublishPatternDialog
          kind={kind}
          idPrefix={idPrefix}
          audience={audience}
          vens={vens}
          types={types}
          event={wanted}
          draft={shown}
          repeatsUntil={preview.data?.repeatsUntil ?? null}
          onClose={() => setPublishOpen(false)}
          onPublished={(r) => {
            setLastResult(r);
            onPublished?.(r);
          }}
        />
      )}
    </Stack>
  );
}

/** What the last publish did: when, and any event the BFF could not remove (still on the VTN). */
function PublishedNote({ result, idPrefix }: { result: SteeringPublished; idPrefix: string }) {
  return (
    <Typography variant="caption" component="div" data-testid={`${idPrefix}-published-note`}>
      Published “{result.event.eventName}”{result.event.createdDateTime ? ` at ${localStamp(result.event.createdDateTime)}` : ""}
      {result.removed.length > 0 && `, replacing ${result.removed.map((r) => r.eventName ?? r.eventID).join(", ")}`}.
      {result.notRemoved.length > 0 && (
        <Typography component="span" variant="caption" color="error" data-testid={`${idPrefix}-not-removed`}>
          {" "}Could not remove {result.notRemoved.map((r) => r.eventName ?? r.eventID).join(", ")}: it is still on the VTN.
        </Typography>
      )}
    </Typography>
  );
}

/** Says what publishing will do, then does it: the audience, the events it removes, how long receivers repeat it. */
function PublishPatternDialog({
  kind,
  idPrefix,
  audience,
  vens,
  types,
  event,
  draft,
  repeatsUntil,
  onClose,
  onPublished,
}: {
  kind: SignalKind;
  idPrefix: string;
  audience: Audience;
  vens: string[];
  types: string[];
  event: ReturnType<typeof toEventInput>;
  draft: SignalDraft;
  repeatsUntil: string | null;
  onClose: () => void;
  onPublished: (r: SteeringPublished) => void;
}) {
  const replaced = useSteeringReplaced(types, vens, true);
  const publish = useSteeringPublish();
  const minutes = patternMinutes(draft);
  return (
    <Dialog open onClose={onClose} maxWidth="sm" fullWidth>
      <DialogTitle>Publish {kind.id}</DialogTitle>
      <DialogContent>
        <Stack spacing={1}>
          <Typography>
            <strong>{event.eventName}</strong>: a 24 h pattern of {draft.intervals.length} intervals of {minutes} min,
            repeating every day from {localStamp(draft.intervals[0].start)}.
          </Typography>
          <Typography data-testid="publish-targets">Reaches: {audience.label}</Typography>
          <Typography data-testid="publish-replaced">
            {replaced.isLoading
              ? "Reading the events it replaces…"
              : replaced.isError
                ? "The events it replaces could not be read."
                : (replaced.data ?? []).length === 0
                  ? `No active ${kind.id} event reaches only these VENs; nothing is removed.`
                  : `Removes: ${(replaced.data ?? []).map((r) => `${r.eventName ?? r.eventID} (${r.vens.length} VENs)`).join(", ")}.`}
          </Typography>
          <Typography variant="body2" color="text.secondary" data-testid="publish-repeats-until">
            {repeatsUntil
              ? `Receivers repeat it as declared, each reading at most 2000 intervals ahead of its now (today up to ${localStamp(repeatsUntil)}).`
              : "Receivers repeat it without an end."}
          </Typography>
          {publish.isError && (
            <Typography color="error" data-testid="publish-error">
              The publish failed: {String(publish.error)}
            </Typography>
          )}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="contained"
          disabled={publish.isPending}
          data-testid={`${idPrefix}-publish-confirm`}
          onClick={() =>
            publish.mutate(
              { event, payloadTypes: types, vens, kind: kind.id, audience: audience.label, draft },
              {
                onSuccess: (r) => {
                  onPublished(r);
                  onClose();
                },
              },
            )
          }
        >
          Publish
        </Button>
      </DialogActions>
    </Dialog>
  );
}

/** "Save as…" and the "Saved ▾" list: drafts kept by the BFF, per kind. */
function SavedDrafts({
  kind,
  idPrefix,
  draft,
  publishedId,
  nowMs,
  onLoad,
}: {
  kind: SignalKind;
  idPrefix: string;
  draft: SignalDraft;
  publishedId?: number;
  nowMs: number;
  onLoad: (d: SignalDraft) => void;
}) {
  const saved = useSteeringDrafts(kind.id);
  const save = useSaveSteeringDraft();
  const remove = useDeleteSteeringDraft();
  const [naming, setNaming] = useState<string | null>(null);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const list = saved.data ?? [];
  return (
    <>
      <Button size="small" variant="outlined" onClick={() => setNaming(draft.eventName || `${kind.id} ${localStamp(nowMs)}`)} data-testid={`${idPrefix}-save-as`}>
        Save as…
      </Button>
      <Button
        size="small"
        variant="outlined"
        disabled={list.length === 0}
        onClick={(e) => setAnchor(e.currentTarget)}
        data-testid={`${idPrefix}-saved`}
      >
        Saved ▾
      </Button>
      <Menu anchorEl={anchor} open={!!anchor} onClose={() => setAnchor(null)}>
        {list.map((d) => (
          <MenuItem
            key={d.name}
            dense
            data-testid={`${idPrefix}-saved-${d.name}`}
            onClick={() => {
              onLoad(rotateToNow(d.draft as SignalDraft, nowMs));
              setAnchor(null);
            }}
          >
            <ListItemText primary={d.name} secondary={localStamp(d.savedAt)} />
            <IconButton
              size="small"
              aria-label={`delete ${d.name}`}
              onClick={(e) => {
                e.stopPropagation();
                remove.mutate({ kind: kind.id, name: d.name });
              }}
            >
              ×
            </IconButton>
          </MenuItem>
        ))}
      </Menu>
      {naming !== null && (
        <Dialog open onClose={() => setNaming(null)}>
          <DialogTitle>Save the draft</DialogTitle>
          <DialogContent>
            <TextField
              autoFocus
              size="small"
              label="Name"
              value={naming}
              onChange={(e) => setNaming(e.target.value)}
              inputProps={{ "data-testid": `${idPrefix}-save-name` }}
              sx={{ mt: 1, minWidth: 280 }}
            />
            {save.isError && <Typography color="error">The draft could not be saved.</Typography>}
          </DialogContent>
          <DialogActions>
            <Button onClick={() => setNaming(null)}>Cancel</Button>
            <Button
              variant="contained"
              disabled={naming.trim() === "" || save.isPending}
              data-testid={`${idPrefix}-save-confirm`}
              onClick={() => save.mutate({ kind: kind.id, name: naming.trim(), draft, publishedId }, { onSuccess: () => setNaming(null) })}
            >
              Save
            </Button>
          </DialogActions>
        </Dialog>
      )}
    </>
  );
}
