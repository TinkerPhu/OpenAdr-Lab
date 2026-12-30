import { useMemo, useState } from "react";
import {
  Alert,
  Button,
  IconButton,
  MenuItem,
  Stack,
  TextField,
  Typography,
} from "@mui/material";
import ArrowUpwardIcon from "@mui/icons-material/ArrowUpward";
import ArrowDownwardIcon from "@mui/icons-material/ArrowDownward";
import { Customized } from "recharts";
import {
  useSaveSteeringTarget,
  useSteeringFlexibility,
  useSteeringGap,
  useSteeringTargetFromPlan,
} from "../api/hooks";
import { fleetLowestKw } from "../utils/advisorLimits";
import type { GapRow, TargetShape } from "../api/types";
import type { EditableSeries } from "../utils/signalDraft";
import { stepValue } from "../utils/chartEdit";
import {
  TARGET_KEY,
  TARGET_STEPS_KW,
  targetBands,
  targetEntry,
  targetSeries,
  targetSlots,
} from "../utils/steeringTarget";
import { DraftEditLayer } from "./DraftEditLayer";
import { HourStrip } from "./HourStrip";
import { SteeringChart, STEERING_AXIS_ID, type BandHalfWidth } from "./SteeringChart";

/** Hours a target started from the plan covers: the cockpit's whole window (the BFF's `MAX_SLOTS`). */
const NEW_TARGET_HOURS = 48;

/** A kW figure in an hour strip cell: the unit is in the strip's caption. */
const kwShort = (v: number | null) => (v === null ? "—" : v.toFixed(1));
const hhmm = (iso: string) => new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/**
 * The target fleet curve: drawn by dragging on the chart or nudged hour by hour, kept by the BFF,
 * and set against the fleet plan over the steered VENs.
 *
 * Edits stay on the page until saved; the gap is the BFF's (`steering_gap`), measured on the saved
 * target, so while there are unsaved edits the gap column says so instead of guessing.
 *
 * While no target is stored, the editor opens on the plan as an unsaved target (the BFF's
 * `draftTarget`, the slots "Start from the plan" would save), so there is a line to drag at once.
 * It is stored only by Save: a target nobody chose would read as a decision, and would go stale
 * as the fleet replans (operator, 2026-12-29).
 */
export function TargetEditor({
  vens,
  nowMs,
  bandKw,
  window,
  tickMinutes,
  fleetLimitAt,
}: {
  /** The steered VENs; empty is every VEN. */
  vens: string[];
  /** The steered VENs' summed import limit at a time, drawn beside the plan (`SteeringChart`). */
  fleetLimitAt?: (atMs: number) => number | null;
  nowMs: number;
  bandKw?: BandHalfWidth;
  /** The cockpit's time axis, shared with the tariff and limit charts above the chart. */
  window?: { tMin: number; tMax: number };
  tickMinutes?: number;
}) {
  const gap = useSteeringGap(vens);
  const flexibility = useSteeringFlexibility(vens);
  const lowestKw = useMemo(() => fleetLowestKw(flexibility.data?.hours), [flexibility.data]);
  const save = useSaveSteeringTarget();
  const fromPlan = useSteeringTargetFromPlan();
  const [stepKw, setStepKw] = useState<number>(5);
  const [capKw, setCapKw] = useState<string>("");
  const [edited, setEdited] = useState<EditableSeries | null>(null);

  const stored = gap.data?.target;
  const entry = targetEntry(stepKw);
  // The plan as an unsaved target, while nothing is stored.
  const fromPlanDraft = useMemo(() => {
    const slots = gap.data?.draftTarget ?? [];
    return gap.data?.target.slots.length === 0 && slots.length > 0 ? targetSeries(slots) : null;
  }, [gap.data]);
  // What is on screen but not stored: the operator's edits, else the draft from the plan.
  const unsaved = edited ?? fromPlanDraft;
  const series = useMemo(
    () => unsaved ?? targetSeries(stored?.slots ?? []),
    [unsaved, stored],
  );
  const rows: GapRow[] = useMemo(() => {
    if (!unsaved) return gap.data?.gap.rows ?? [];
    // Unsaved: the plan of each hour beside the target, and no gap until it is measured.
    const planned = new Map((gap.data?.planHours ?? []).map((h) => [h.start, h]));
    return series.intervals.map((r) => {
      const hour = planned.get(r.start);
      return {
        start: r.start,
        end: r.end,
        plannedKw: hour?.plannedKw ?? null,
        contributingVens: hour?.contributingVens ?? 0,
        complete: hour?.complete ?? false,
        targetKw: r.values[TARGET_KEY] ?? 0,
        gapKw: null,
      };
    }) as GapRow[];
  }, [gap.data, unsaved, series]);

  if (gap.isError) {
    return (
      <Alert severity="info" data-testid="target-unavailable">
        The steering store is not connected, so no target can be kept.
      </Alert>
    );
  }
  if (!gap.data || !stored) {
    return <Typography variant="body2">Reading the target…</Typography>;
  }

  const dirty = unsaved !== null;
  const cap = Number(capKw);
  const capValid = capKw.trim() !== "" && Number.isFinite(cap);
  const startFromPlan = (shape: TargetShape) => {
    setEdited(null);
    fromPlan.mutate({ expectedVersion: stored.version, hours: NEW_TARGET_HOURS, vens, shape });
  };
  const error = (save.error ?? fromPlan.error) as Error | null;

  return (
    <Stack spacing={1} data-testid="target-editor">
      <Stack direction="row" spacing={1} alignItems="center">
        <Button
          size="small"
          variant="outlined"
          onClick={() => startFromPlan({ kind: "plan" })}
          data-testid="target-from-plan"
        >
          Start from the plan
        </Button>
        <Button
          size="small"
          variant="outlined"
          onClick={() => startFromPlan({ kind: "flatten" })}
          data-testid="target-flatten"
          title="Every planned hour at the plan's mean: the same energy, no peaks"
        >
          Flatten
        </Button>
        <TextField
          size="small"
          label="Cap"
          value={capKw}
          onChange={(e) => setCapKw(e.target.value)}
          inputProps={{ "data-testid": "target-cap-kw", inputMode: "decimal" }}
          InputProps={{ endAdornment: "kW" }}
          sx={{ width: 110 }}
        />
        <Button
          size="small"
          variant="outlined"
          disabled={!capValid}
          onClick={() => startFromPlan({ kind: "cap", capKw: cap })}
          data-testid="target-cap"
          title="The plan with no hour above the cap; the energy above it moves into the lowest hours"
        >
          Cap
        </Button>
        <TextField
          select
          size="small"
          label="Step"
          value={stepKw}
          onChange={(e) => setStepKw(Number(e.target.value))}
          inputProps={{ "data-testid": "target-step" }}
          sx={{ width: 100 }}
        >
          {TARGET_STEPS_KW.map((s) => (
            <MenuItem key={s} value={s}>
              {s} kW
            </MenuItem>
          ))}
        </TextField>
        <Button
          size="small"
          variant="contained"
          disabled={!dirty || save.isPending}
          onClick={() =>
            save.mutate(
              { expectedVersion: stored.version, slots: targetSlots(series) },
              { onSuccess: () => setEdited(null) },
            )
          }
          data-testid="target-save"
        >
          Save target
        </Button>
        <Button
          size="small"
          disabled={edited === null}
          onClick={() => setEdited(null)}
          data-testid="target-discard"
          title={fromPlanDraft ? "Back to the current plan" : "Back to the saved target"}
        >
          Discard
        </Button>
        <Button
          size="small"
          color="warning"
          disabled={stored.slots.length === 0}
          onClick={() => {
            setEdited(null);
            save.mutate({ expectedVersion: stored.version, slots: [] });
          }}
          data-testid="target-clear"
        >
          Clear target
        </Button>
      </Stack>
      {error && (
        <Alert severity="warning" data-testid="target-error">
          {error.message}
        </Alert>
      )}

      <SteeringChart
        rows={rows}
        planHours={gap.data.planHours}
        window={window}
        tickMinutes={tickMinutes}
        nowMs={nowMs}
        bandKw={bandKw}
        lowestKw={lowestKw}
        fleetLimitAt={fleetLimitAt}
        overlay={
          series.intervals.length > 0 ? (
            <Customized
              component={DraftEditLayer}
              axisId={STEERING_AXIS_ID}
              draft={series}
              registry={{ [TARGET_KEY]: entry }}
              bands={targetBands(series)}
              onChange={(next: EditableSeries) => setEdited(next)}
            />
          ) : undefined
        }
      />

      <Typography variant="body2" data-testid="target-mean-gap">
        {edited
          ? "Unsaved changes: save the target to measure the gap."
          : fromPlanDraft
            ? "No target is saved: this is the plan as a draft. Shape it, then save the target to measure the gap."
          : gap.data.gap.meanAbsGapKw === null
            ? `No complete hour yet over ${gap.data.gap.steeredVens} VENs.`
            : `Mean gap ${gap.data.gap.meanAbsGapKw.toFixed(1)} kW over ${gap.data.gap.completeRows} complete hours, ${gap.data.gap.steeredVens} VENs.`}
      </Typography>

      {series.intervals.length === 0 && (
        <Typography variant="body2" color="text.secondary" data-testid="target-nothing-to-drag">
          Nothing to drag yet: no target is saved and no VEN has published a plan for the next 48 h.
        </Typography>
      )}

      {rows.length > 0 && (
        <HourStrip
          testId="target-gap-table"
          columns={rows.map((r, i) => ({ start: r.start, testId: `gap-row-${i}` }))}
          rows={[
            { label: "Planned", cellTestId: (i) => `planned-value-${i}`, cell: (i) => kwShort(rows[i].plannedKw) },
            {
              label: "Target",
              cell: (i) => (
                <Stack alignItems="center" spacing={0}>
                  <IconButton
                    size="small"
                    sx={{ p: 0 }}
                    aria-label={`raise ${hhmm(rows[i].start)}`}
                    onClick={() => setEdited(stepValue(series, i, TARGET_KEY, 1, entry))}
                    data-testid={`target-up-${i}`}
                  >
                    <ArrowUpwardIcon fontSize="inherit" />
                  </IconButton>
                  <span data-testid={`target-value-${i}`}>{kwShort(rows[i].targetKw)}</span>
                  <IconButton
                    size="small"
                    sx={{ p: 0 }}
                    aria-label={`lower ${hhmm(rows[i].start)}`}
                    onClick={() => setEdited(stepValue(series, i, TARGET_KEY, -1, entry))}
                    data-testid={`target-down-${i}`}
                  >
                    <ArrowDownwardIcon fontSize="inherit" />
                  </IconButton>
                </Stack>
              ),
            },
            {
              label: "Gap",
              cellTestId: (i) => `gap-value-${i}`,
              cell: (i) => {
                const g = rows[i].gapKw;
                return g === null ? "—" : `${g > 0 ? "+" : ""}${g.toFixed(1)}`;
              },
            },
            {
              label: "VENs",
              cellTestId: (i) => (rows[i].complete ? undefined : `gap-incomplete-${i}`),
              cell: (i) =>
                rows[i].complete
                  ? `${rows[i].contributingVens}`
                  : `${rows[i].contributingVens} of ${gap.data.gap.steeredVens} VENs`,
            },
          ]}
        />
      )}
      {rows.length > 0 && (
        <Typography variant="caption" color="text.secondary">
          kW per hour; positive = import. Gap = planned − target.
        </Typography>
      )}
    </Stack>
  );
}
