import { useMemo, useState } from "react";
import {
  Alert,
  Button,
  Checkbox,
  Chip,
  FormControlLabel,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableRow,
  TextField,
  Typography,
} from "@mui/material";
import {
  useEvents,
  useFleetPower,
  useFleetSignals,
  useAssumedTariffs,
  usePrograms,
  useSignalRegistry,
  useStartSteeringRun,
  useSteeringFlexibility,
  useSteeringGap,
  useSteeringRun,
  useSteeringRunAction,
} from "../api/hooks";
import type { AdvisorRun, AdvisorStrategy, FleetVenLive, StopReason, SuggestedHour, VtnEvent } from "../api/types";
import { advisorDraft } from "../utils/advisorDraft";
import { IMPORT_LIMIT, limitDrafts, STRATEGIES, STRATEGY_LABELS } from "../utils/advisorLimits";
import { LimitsTable } from "./AdvisorLimits";
import { HourStrip } from "./HourStrip";
import { replacedPriorities, toEventInput } from "../utils/signalDraft";
import { TARIFF_KIND } from "../utils/signalKinds";

/** What a frozen run's chip says: while open, how many of its VENs report their forecasts pinned. */
function frozenLabel(run: AdvisorRun, open: boolean, live: FleetVenLive[]): string {
  if (!open) return "Forecasts were frozen";
  const steered = run.vens.length === 0 ? live : live.filter((v) => run.vens.includes(v.venName));
  const pinned = steered.filter((v) => v.forecastPin?.pinned).length;
  return `Forecasts frozen: ${pinned} of ${steered.length} VENs pinned`;
}

/** The tariff ahead the advisor starts from: as far as the longest target reaches. */
const SIGNALS_AHEAD_MINUTES = 48 * 60;

const STOP_WORDS: Record<StopReason, string> = {
  target_reached: "target reached: the mean gap fell below the threshold",
  no_improvement: "stopped: two rounds without the gap falling",
  rounds_used: "the rounds asked for are used",
  nothing_to_steer: "nothing to steer: no hour has every steered VEN planned",
};

const hhmm = (iso: string) => new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
const eur = (v: number | null) => (v === null ? "—" : v.toFixed(2));
const kw = (v: number | null | undefined) => (v === null || v === undefined ? "—" : `${v.toFixed(1)} kW`);

function SuggestionTable({ hours }: { hours: SuggestedHour[] }) {
  const changed = hours.filter((h) => h.from.importEurPerKwh !== h.to.importEurPerKwh);
  if (changed.length === 0) {
    return <Typography variant="body2">No hour has a gap the price step can act on.</Typography>;
  }
  return (
    <HourStrip
      testId="advisor-suggestion"
      minCellWidth={64}
      columns={changed.map((h) => ({ start: h.start, testId: `advisor-hour-${hhmm(h.start)}` }))}
      rows={[
        { label: "Gap", cell: (i) => kw(changed[i].gapKw) },
        {
          label: "Import EUR/kWh",
          cell: (i) => (
            <>
              {eur(changed[i].from.importEurPerKwh)} → {eur(changed[i].to.importEurPerKwh)}
              {changed[i].limited && <Chip size="small" label="limited" sx={{ ml: 0.5 }} />}
            </>
          ),
        },
        {
          label: "Export EUR/kWh",
          cell: (i) => `${eur(changed[i].from.exportEurPerKwh)} → ${eur(changed[i].to.exportEurPerKwh)}`,
        },
      ]}
    />
  );
}

function RoundsTable({ run }: { run: AdvisorRun }) {
  const means = [run.baseline.meanAbsGapKw, ...run.rounds.map((r) => r.gap?.meanAbsGapKw ?? null)];
  return (
    <Stack spacing={1}>
      <Typography variant="body2" data-testid="advisor-trend">
        Mean gap: {means.map((m) => kw(m)).join(" → ")}
      </Typography>
      {run.rounds.length > 0 && (
        <Table size="small" data-testid="advisor-rounds">
          <TableHead>
            <TableRow>
              <TableCell>Round</TableCell>
              <TableCell>Published</TableCell>
              <TableCell>Hours changed</TableCell>
              <TableCell>Replans</TableCell>
              <TableCell>Mean gap</TableCell>
              {STRATEGIES[run.strategy].limits && <TableCell>Unserved</TableCell>}
            </TableRow>
          </TableHead>
          <TableBody>
            {run.rounds.map((r) => (
              <TableRow key={r.n} data-testid={`advisor-round-${r.n}`}>
                <TableCell>{r.n}</TableCell>
                <TableCell>{new Date(r.publishedAt).toLocaleTimeString()}</TableCell>
                <TableCell>{r.changes.length}</TableCell>
                <TableCell>
                  {r.replan?.label ?? "waiting…"}
                  {r.partial && <Chip size="small" color="warning" label="partial" sx={{ ml: 1 }} />}
                </TableCell>
                <TableCell>{r.gap ? kw(r.gap.meanAbsGapKw) : "—"}</TableCell>
                {STRATEGIES[run.strategy].limits && (
                  <TableCell data-testid={`advisor-round-${r.n}-unserved`}>
                    {r.unservedKwh === null ? "—" : `${r.unservedKwh.toFixed(1)} kWh`}
                  </TableCell>
                )}
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </Stack>
  );
}

type Check = { ok: boolean; text: string };

/**
 * What Start needs, as a checklist the operator can work down: a saved target (section 2), a
 * tariff to start from, and for limits the VENs' reach. The same conditions `canStart` reads.
 */
function AdvisorChecklist({ targetHours, tariff, limits }: { targetHours: number; tariff: Check; limits: Check | null }) {
  const items: (Check & { id: string })[] = [
    {
      id: "target",
      ok: targetHours > 0,
      text:
        targetHours > 0
          ? `A target is saved (${targetHours} hours).`
          : "Save a target first: section 2, shape the green line, then Save.",
    },
    { id: "tariff", ...tariff, text: tariff.ok ? `Tariff: ${tariff.text}.` : tariff.text },
    ...(limits ? [{ id: "limits", ...limits, text: limits.ok ? `Limits: ${limits.text}.` : limits.text }] : []),
  ];
  return (
    <Stack spacing={0.25} data-testid="advisor-checklist">
      <Typography variant="body2">
        How it works: Start publishes one tariff event of its own for the steered VENs. Each round moves
        an hour&apos;s price up where the plan is above the target and down where it is below, waits until
        the VENs have replanned, and measures again. Accept and publish runs one round, Run n rounds runs
        several; Stop ends it, Undo deletes its event.
      </Typography>
      {items.map((c) => (
        <Typography
          key={c.id}
          variant="body2"
          color={c.ok ? "success.main" : "warning.main"}
          data-testid={`advisor-check-${c.id}`}
        >
          {c.ok ? "✓" : "✗"} {c.text}
        </Typography>
      ))}
    </Stack>
  );
}

/**
 * The steering advisor: start a run that tunes the tariff of the steered VENs, their import limits
 * (one limit event per VEN, split by each VEN's room), or both, toward the target,
 * accept its suggestions one at a time or let a few rounds run, and stop or undo it at any time.
 * The run is the BFF's (`steering_run`): this panel starts it, shows it and sends commands; every
 * number shown is the BFF's.
 */
export function AdvisorPanel({ vens, nowMs }: { vens: string[]; nowMs: number }) {
  const runQuery = useSteeringRun();
  const action = useSteeringRunAction();
  const startRun = useStartSteeringRun();
  const gap = useSteeringGap(vens);
  const signals = useFleetSignals(60, SIGNALS_AHEAD_MINUTES);
  const assumed = useAssumedTariffs(SIGNALS_AHEAD_MINUTES);
  const events = useEvents();
  const registry = useSignalRegistry();
  const programs = usePrograms();
  const [thresholdKw, setThresholdKw] = useState(2);
  const [rounds, setRounds] = useState(3);
  const [k0, setK0] = useState(0.005);
  const [maxStep, setMaxStep] = useState(0.1);
  const [freeze, setFreeze] = useState(true);
  const [strategy, setStrategy] = useState<AdvisorStrategy>("prices");
  const fleet = useFleetPower();
  const flexibility = useSteeringFlexibility(vens);
  const withLimits = STRATEGIES[strategy].limits;
  const common = STRATEGIES[strategy].common;

  const run = runQuery.data?.run ?? null;
  const busy = runQuery.data?.busy ?? false;
  const open = run !== null && (run.state === "suggesting" || run.state === "waiting");
  const allEvents: VtnEvent[] = useMemo(() => events.data ?? [], [events.data]);

  const draft = useMemo(() => {
    if (!registry.data) return { ok: false as const, reason: "Reading the signal registry…" };
    return advisorDraft({
      target: gap.data?.target.slots ?? [],
      vens,
      signals: signals.data,
      events: allEvents,
      registry: registry.data,
      nowMs,
      fallbackProgramID: programs.data?.[0]?.id ?? "",
      assumed: assumed.data,
    });
  }, [registry.data, gap.data, vens, signals.data, allEvents, nowMs, programs.data, assumed.data]);
  const limits = useMemo(
    () =>
      limitDrafts({
        target: gap.data?.target.slots ?? [],
        vens,
        hours: flexibility.data?.hours,
        programID: draft.ok ? draft.draft.programID : (programs.data?.[0]?.id ?? ""),
        nowMs,
        common,
      }),
    [gap.data, vens, flexibility.data, draft, programs.data, nowMs, common],
  );
  const canStart = draft.ok && (!withLimits || limits.ok);

  function start() {
    if (!draft.ok || !registry.data || (withLimits && !limits.ok)) return;
    const reg = registry.data;
    const price = reg[TARIFF_KIND.types[0]];
    const limitPriorities = replacedPriorities(allEvents, [IMPORT_LIMIT]);
    startRun.mutate({
      event: toEventInput(draft.draft, reg, replacedPriorities(allEvents, draft.draft.types)),
      limitEvents:
        withLimits && limits.ok
          ? limits.drafts.map((d) => ({ ven: d.ven, event: toEventInput(d.draft, reg, limitPriorities) }))
          : [],
      start: {
        vens,
        thresholdKw,
        freeze,
        strategy,
        settings: {
          k0EurPerKwhPerKw: k0,
          maxStepEurPerKwh: maxStep,
          damping: 0.7,
          priceMinEurPerKwh: price.min,
          priceMaxEurPerKwh: price.max,
          priceStepEurPerKwh: price.step,
        },
      },
    });
  }
  const post = (path: string, body?: unknown) => action.mutate({ path, body });
  const error = (action.error ?? startRun.error) as Error | null;

  if (runQuery.isError) {
    return (
      <Alert severity="info" data-testid="advisor-unavailable">
        The steering store is not connected, so the advisor cannot run.
      </Alert>
    );
  }

  return (
    <Stack spacing={1} data-testid="advisor-panel">
      {error && (
        <Alert severity="warning" data-testid="advisor-error">
          {error.message}
        </Alert>
      )}

      {!open && (
        <Stack spacing={1}>
          <AdvisorChecklist
            targetHours={gap.data?.target.slots.length ?? 0}
            tariff={draft.ok ? { ok: true, text: `starts from ${draft.fromTariff}` } : { ok: false, text: draft.reason }}
            limits={withLimits ? (limits.ok ? { ok: true, text: "every steered VEN reports its reach" } : { ok: false, text: limits.reason }) : null}
          />
          <Stack direction="row" spacing={1} alignItems="center">
            <TextField
              select
              size="small"
              label="Steer with"
              value={strategy}
              onChange={(e) => setStrategy(e.target.value as AdvisorStrategy)}
              SelectProps={{ native: true }}
              inputProps={{ "data-testid": "advisor-strategy" }}
              sx={{ width: 220 }}
            >
              {(Object.keys(STRATEGY_LABELS) as AdvisorStrategy[]).map((k) => (
                <option key={k} value={k}>
                  {STRATEGY_LABELS[k]}
                </option>
              ))}
            </TextField>
            <TextField
              size="small"
              type="number"
              label="Stop below (kW)"
              value={thresholdKw}
              onChange={(e) => setThresholdKw(Number(e.target.value))}
              inputProps={{ "data-testid": "advisor-threshold", step: 0.5, min: 0 }}
              sx={{ width: 140 }}
            />
            <TextField
              size="small"
              type="number"
              label="Gain (EUR/kWh per kW)"
              value={k0}
              onChange={(e) => setK0(Number(e.target.value))}
              inputProps={{ "data-testid": "advisor-gain", step: 0.001, min: 0 }}
              sx={{ width: 180 }}
            />
            <TextField
              size="small"
              type="number"
              label="Max change per round"
              value={maxStep}
              onChange={(e) => setMaxStep(Number(e.target.value))}
              inputProps={{ "data-testid": "advisor-max-step", step: 0.01, min: 0 }}
              sx={{ width: 170 }}
            />
            <FormControlLabel
              control={
                <Checkbox
                  checked={freeze}
                  onChange={(e) => setFreeze(e.target.checked)}
                  inputProps={{ "data-testid": "advisor-freeze" } as React.InputHTMLAttributes<HTMLInputElement>}
                />
              }
              label="Freeze forecasts during the run"
              title="The steered VENs hold the weather forecast and the forecaster's series they have at the start (at most 6 h), so the plans change only because of the prices"
            />
            <Button
              variant="contained"
              disabled={!canStart || startRun.isPending}
              onClick={start}
              data-testid="advisor-start"
            >
              Start advisor
            </Button>
          </Stack>
          {!draft.ok && (
            <Typography variant="body2" color="text.secondary" data-testid="advisor-cannot-start">
              {draft.reason}
            </Typography>
          )}
          {draft.ok && withLimits && !limits.ok && (
            <Typography variant="body2" color="text.secondary" data-testid="advisor-cannot-limit">
              {limits.reason}
            </Typography>
          )}
          {draft.ok && (
            <Typography variant="body2" color="text.secondary" data-testid="advisor-starts-from">
              Starts from {draft.fromTariff}, as one event of its own for{" "}
              {vens.length === 0 ? "every VEN" : vens.join(", ")}.
              {draft.mixed && " The steered VENs are on more than one tariff; all start from this one."}
              {withLimits &&
                limits.ok &&
                (common
                  ? " They also get one import-limit event together, starting at the most any of them could import."
                  : ` Each VEN also gets an import-limit event, starting at the most it could import (${limits.drafts.length} events).`)}
            </Typography>
          )}
        </Stack>
      )}

      {run && (
        <Stack spacing={1} data-testid="advisor-run">
          <Stack direction="row" spacing={1} alignItems="center">
            <Chip label={`Run ${run.id}: ${run.state}`} data-testid="advisor-state" />
            <Chip size="small" label={STRATEGY_LABELS[run.strategy]} data-testid="advisor-run-strategy" />
            {run.frozen && (
              <Chip
                size="small"
                color={open ? "info" : "default"}
                label={frozenLabel(run, open, fleet.data?.vens ?? [])}
                data-testid="advisor-frozen"
              />
            )}
            {run.stopReason && (
              <Typography variant="body2" data-testid="advisor-stop-reason">
                {STOP_WORDS[run.stopReason]}
              </Typography>
            )}
            {run.note && (
              <Typography variant="body2" color="warning.main" data-testid="advisor-note">
                {run.note}
              </Typography>
            )}
          </Stack>

          {run.state === "suggesting" && !busy && (
            <>
              {STRATEGIES[run.strategy].prices && <SuggestionTable hours={run.suggestion} />}
              {STRATEGIES[run.strategy].limits && (
                <LimitsTable
                  hours={run.limitSuggestion}
                  common={STRATEGIES[run.strategy].common}
                  testId="advisor-limit-suggestion"
                />
              )}
              <Stack direction="row" spacing={1} alignItems="center">
                <Button variant="contained" onClick={() => post("/current/accept")} data-testid="advisor-accept">
                  Accept and publish
                </Button>
                <TextField
                  size="small"
                  type="number"
                  label="Rounds"
                  value={rounds}
                  onChange={(e) => setRounds(Number(e.target.value))}
                  inputProps={{ "data-testid": "advisor-rounds-count", min: 1, max: 10 }}
                  sx={{ width: 90 }}
                />
                <Button variant="outlined" onClick={() => post("/current/auto", { rounds })} data-testid="advisor-auto">
                  Run {rounds} rounds
                </Button>
              </Stack>
            </>
          )}
          {(run.state === "waiting" || busy) && (
            <Typography variant="body2" data-testid="advisor-waiting">
              Round {run.rounds.length} published; waiting for the VENs to replan
              {run.rounds[run.rounds.length - 1]?.replan ? ` (${run.rounds[run.rounds.length - 1].replan?.label})` : ""}.
            </Typography>
          )}

          <Stack direction="row" spacing={1}>
            {open && (
              <Button onClick={() => post("/current/stop")} data-testid="advisor-stop">
                Stop
              </Button>
            )}
            {run.state !== "undone" && (
              <Button color="warning" onClick={() => post("/current/undo")} data-testid="advisor-undo">
                {run.limitEvents.length > 0 ? "Undo (delete its events)" : "Undo (delete its event)"}
              </Button>
            )}
          </Stack>

          <RoundsTable run={run} />
        </Stack>
      )}
    </Stack>
  );
}
