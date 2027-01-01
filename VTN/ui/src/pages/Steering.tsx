import { useCallback, useEffect, useMemo, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { Alert, Box, Paper, Stack, Tab, Tabs, Typography } from "@mui/material";
import { useFleetPower, useFleetSignals, usePlannedSignals } from "../api/hooks";
import type { FleetSignals } from "../api/types";
import { COCKPIT_WINDOW } from "../components/fleetChartWindow";
import { ObjectiveControl } from "../components/ObjectiveControl";
import { PublishedTiles } from "../components/PublishedTiles";
import { SignalEditor } from "../components/SignalEditor";
import { SignalEffectPicker } from "../components/SignalEffectCard";
import { VenPicker } from "../components/VenPicker";
import { rotateToNow, withSlices, type SelectMode, type Slices } from "../utils/dayPattern";
import type { SignalDraft } from "../utils/signalDraft";
import { LIMIT_KIND, TARIFF_KIND, type SignalKind } from "../utils/signalKinds";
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

/** The editor's tabs; the chosen one is kept in the URL (`?lever=`). */
const LEVERS = [
  { id: "tariff", label: "Tariff", kind: TARIFF_KIND },
  { id: "limits", label: "Limits", kind: LIMIT_KIND },
] as const;
type Lever = (typeof LEVERS)[number]["id"];

function useLever(): [Lever, (l: Lever) => void] {
  const [params, setParams] = useSearchParams();
  const raw = params.get("lever");
  const lever: Lever = LEVERS.some((l) => l.id === raw) ? (raw as Lever) : "tariff";
  const setLever = useCallback(
    (l: Lever) =>
      setParams(
        (prev) => {
          const next = new URLSearchParams(prev);
          if (l === "tariff") next.delete("lever");
          else next.set("lever", l);
          return next;
        },
        { replace: true },
      ),
    [setParams],
  );
  return [lever, setLever];
}

/** The signals of the chosen VENs only (empty: every VEN). */
const scoped = (signals: FleetSignals | undefined, vens: string[]): FleetSignals | undefined =>
  signals && vens.length > 0 ? { ...signals, vens: signals.vens.filter((v) => vens.includes(v.venName)) } : signals;

/**
 * Steering the lab fleet from one page, the fleet cockpit (UC 16): choose the VENs and their
 * objective, edit the tariff or the limits they plan under as a 24 h pattern that repeats every
 * day, publish it in place of what is in force, and see how each VEN replanned.
 *
 * Four cards, top to bottom: the VENs (kept in view), the last published patterns of the open tab
 * (a click loads one into the editor), the editor (Tariff and Limits tabs, which switch only this card), and the
 * fleet plan before the last publish against now, with the signals each plan was made with and
 * what each VEN changed, per hour and asset.
 *
 * One clock and one time axis: every chart draws the next 48 h (`COCKPIT_WINDOW`) in local time.
 * One selection of time for the page (`dayPattern`'s slices): a cell or a drag in the editor, an
 * hour on the plan or in the analysis selects that time of day everywhere, on both days.
 *
 * Whom the page steers is one value, the scope (`steeringScope`): the whole fleet, a tag, or VENs
 * ticked one by one. It lives in the URL (`?scope=`), and the editor publishes to its targets.
 */
export function SteeringPage() {
  const live = useFleetPower();
  const nowMs = useMinuteClock();
  const vens = live.data?.vens ?? [];
  const { scope, setScope, tagged, selected, audience } = useSteeringScope(vens.map((v) => v.venName));
  const signals = useFleetSignals(COCKPIT_WINDOW.backMinutes, COCKPIT_WINDOW.aheadMinutes);
  const planned = usePlannedSignals(COCKPIT_WINDOW.aheadMinutes);
  const [lever, setLever] = useLever();
  const openKind = LEVERS.find((l) => l.id === lever)!.kind;
  const [selection, setSelection] = useState<Slices>(new Set());
  const onSelect = useCallback(
    (add: number[], mode: SelectMode) => setSelection((s) => withSlices(s, add, mode)),
    [],
  );
  // The drafts are the page's, one per kind, so a published tile can load into either.
  const [drafts, setDrafts] = useState<Record<SignalKind["id"], SignalDraft | null>>({ tariff: null, limit: null });
  const onDraft = useMemo(() => {
    const of = (id: SignalKind["id"]) => (d: SignalDraft) => setDrafts((all) => ({ ...all, [id]: d }));
    return { tariff: of("tariff"), limit: of("limit") };
  }, []);
  // The published tile the draft was last loaded from: drawn selected, and, while the draft is still
  // that very object, the one a Save as names too. Any edit makes a new draft, so an edited pattern
  // names nothing (the tile stays selected).
  const [fromTile, setFromTile] = useState<{ kind: SignalKind["id"]; id: number; draft: SignalDraft } | null>(null);
  const tileOf = (kind: SignalKind["id"]) =>
    fromTile && fromTile.kind === kind && fromTile.draft === drafts[kind] ? fromTile.id : undefined;
  const mine = useMemo(() => scoped(signals.data, selected), [signals.data, selected]);
  const minePlanned = useMemo(() => scoped(planned.data, selected), [planned.data, selected]);

  return (
    <Stack spacing={2}>
      <Typography variant="h5" data-testid="steering-heading">
        Steering
      </Typography>

      <Paper sx={{ p: 1.5, position: "sticky", top: 0, zIndex: 3 }} elevation={3} data-testid="steering-vens-card">
        <Stack spacing={1}>
          {live.isError && (
            <Alert severity="error" data-testid="steering-live-error">
              The fleet feed could not be read.
            </Alert>
          )}
          <VenPicker vens={tagged} scope={scope} onChange={setScope} />
          <ObjectiveControl vens={vens} selected={selected} />
        </Stack>
      </Paper>

      <PublishedTiles
        kind={openKind}
        signals={signals.data}
        nowMs={nowMs}
        selectedId={fromTile?.kind === openKind.id ? fromTile.id : undefined}
        onLoad={(d, id) => {
          const loaded = rotateToNow(d, nowMs);
          setFromTile({ kind: openKind.id, id, draft: loaded });
          onDraft[openKind.id](loaded);
        }}
      />

      <Paper sx={{ p: 2 }} data-testid="steering-act-card">
        <Tabs value={lever} onChange={(_, v: Lever) => setLever(v)} sx={{ mb: 1 }}>
          {LEVERS.map((l) => (
            <Tab key={l.id} value={l.id} label={l.label} data-testid={`steering-lever-${l.id}`} />
          ))}
        </Tabs>
        {LEVERS.map((l) => (
          <Box key={l.id} hidden={lever !== l.id}>
            <SignalEditor
              kind={l.kind}
              idPrefix={`steer-${l.kind.id}`}
              audience={audience}
              vens={selected}
              nowMs={nowMs}
              window={COCKPIT_WINDOW}
              draft={drafts[l.kind.id]}
              onDraft={onDraft[l.kind.id]}
              publishedId={tileOf(l.kind.id)}
              selection={selection}
              onSelect={onSelect}
              signals={mine}
              planned={minePlanned}
            />
          </Box>
        ))}
      </Paper>

      <Paper sx={{ p: 2 }} data-testid="steering-effect-card">
        <SignalEffectPicker
          nowMs={nowMs}
          window={COCKPIT_WINDOW}
          vens={selected}
          selection={selection}
          onSelect={onSelect}
          onPickVen={(ven) => setScope({ kind: "vens", vens: [ven] })}
        />
      </Paper>
    </Stack>
  );
}
