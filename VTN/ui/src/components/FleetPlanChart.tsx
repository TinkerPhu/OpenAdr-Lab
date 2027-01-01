import { useMemo, useState } from "react";
import { Stack, ToggleButton, ToggleButtonGroup } from "@mui/material";
import { TimeSeriesChart } from "@lab/ui/TimeSeriesChart";
import type { CursorKeys, TimeSeriesSeriesSpec } from "@lab/ui/TimeSeriesChart";
import { EmptyState } from "@lab/ui/EmptyState";
import { minSpanDomain } from "@lab/ui/axisDomain";
import { CELL_CHART_HEIGHT } from "@lab/ui/chartLayout";
import type { FleetPlan } from "../api/types";
import {
  type PlanQuantity,
  PLANNED_EXPORT_KEY,
  PLANNED_IMPORT_KEY,
  REFERENCE_EXPORT_KEY,
  REFERENCE_IMPORT_KEY,
  planRows,
} from "../utils/fleetPlan";
import { fleetChartTicks, FLEET_AXIS_WIDTH, FLEET_TICK_INTERVAL } from "./fleetChartWindow";
import { localTimeTick } from "@lab/ui/localTime";
import type { FleetSignals } from "../api/types";
import { planSignals } from "../utils/planSignals";
import { TARIFF_AXIS } from "../utils/signalKinds";
import { selectionShading } from "./selectionShading";

const AXIS_ID = "plan";
const PRICE_AXIS_ID = TARIFF_AXIS.id;
const PLANNED_IMPORT_COLOR = "#1976d2";
const PLANNED_EXPORT_COLOR = "#ef6c00";

/** The result series, then (when a reference is drawn) the same two, faint, for the plan before. */
const SERIES = [
  { key: PLANNED_IMPORT_KEY, color: PLANNED_IMPORT_COLOR, reference: false },
  { key: PLANNED_EXPORT_KEY, color: PLANNED_EXPORT_COLOR, reference: false },
  { key: REFERENCE_IMPORT_KEY, color: PLANNED_IMPORT_COLOR, reference: true },
  { key: REFERENCE_EXPORT_KEY, color: PLANNED_EXPORT_COLOR, reference: true },
];

const endOf = (plan: FleetPlan) =>
  Date.parse(plan.points[plan.points.length - 1].ts) + plan.stepSeconds * 1000;

type Span = { tMin: number; tMax: number };

/** How the chart reads a quantity: declared here, looked up by the one chart below. */
const QUANTITIES: Record<
  PlanQuantity,
  {
    label: string;
    unit: string;
    /** A planned kW holds for its slot; accumulated energy rises through it. */
    type: "stepAfter" | "linear";
    format: (v: number) => string;
    /** The time the chart spans: every plan's own extent, or the (clipped) rows. */
    span: (rows: { ts: number }[], plans: FleetPlan[], nowMs: number) => Span;
  }
> = {
  power: {
    label: "Power",
    unit: " kW",
    type: "stepAfter",
    format: (v) => `${v.toFixed(2)} kW`,
    span: (_rows, plans, nowMs) => ({
      tMin: plans.length ? Math.min(...plans.map((p) => Date.parse(p.points[0].ts))) : nowMs,
      tMax: plans.length ? Math.max(...plans.map(endOf)) : nowMs,
    }),
  },
  energy: {
    label: "Accumulated energy",
    unit: " kWh",
    type: "linear",
    format: (v) => `${v.toFixed(2)} kWh`,
    span: (rows) => ({ tMin: rows[0].ts, tMax: rows[rows.length - 1].ts }),
  },
};

/**
 * What the fleet intends to import and export over the plan horizon, summed across VENs.
 *
 * Drawn from the plans the VENs adopted (`GET /api/fleet/plan`), not from what the sites did: it is
 * how a change of price shows up minutes after it is published, before the hours it concerns have
 * happened. Import and export are separate series because that is how the plan states them; a
 * single signed line would hide a site importing while another exports. With a `reference` (the plan
 * as it stood before a tariff was published) it is drawn faint behind the current one.
 *
 * Opens on the plan as accumulated energy: each VEN's plan shows its effect the moment that VEN has
 * replanned, and the running totals separate long before the hours they concern have happened.
 * Power is one click away.
 */
export function FleetPlanChart({
  plan,
  reference,
  nowMs,
  tickMinutes = 180,
  window,
  signals,
  hiddenSignals,
  highlights = [],
  onCursorRange,
  height = CELL_CHART_HEIGHT,
}: {
  plan: FleetPlan;
  reference?: FleetPlan;
  nowMs: number;
  /** The time to span instead of the plans' own extent: the Fleet page's look-ahead, shared with
   *  the planned-tariff chart above so a price step sits over the plan change it caused. */
  window?: Span;
  /** Tick spacing; the plan runs ahead for a day, so hours, not minutes. */
  tickMinutes?: number;
  /**
   * The signals each plan was made with (`usePlannedSignals`, now and as of the plan before), drawn
   * faint behind the power: price on its own axis, the fleet's limits on the kW axis. `vens` scopes
   * them to the VENs the change reached (empty: every VEN).
   */
  signals?: { now?: FleetSignals; before?: FleetSignals; vens: string[] };
  /** Signal toggles switched off in the Signals menu (`PlanSignals.toggles` ids). */
  hiddenSignals?: ReadonlySet<string>;
  /** Selected time, shaded behind the lines (the Steering page's time slices). */
  highlights?: { from: number; to: number }[];
  /** A click or drag on the plot, to select time. */
  onCursorRange?: (fromMs: number, toMs: number, keys: CursorKeys) => void;
  /** Plot height in px; the Steering page draws its one plan chart tall. */
  height?: number;
}) {
  const [quantity, setQuantity] = useState<PlanQuantity>("power");
  const { rows, tMin, tMax, values, lines, prices } = useMemo(() => {
    const planned = planRows(plan, reference?.points.length ? reference : undefined, quantity);
    const all = [plan, reference].filter((p): p is FleetPlan => !!p && p.points.length > 0);
    const span =
      window ?? (planned.length ? QUANTITIES[quantity].span(planned, all, nowMs) : { tMin: nowMs, tMax: nowMs });
    const values = planned.flatMap((r) => Object.values(r.values ?? {}));
    // Signals are drawn against power only: an accumulated energy has no price or limit to match.
    if (!signals || quantity !== "power" || planned.length === 0) {
      return { rows: planned, ...span, values, lines: [], prices: [] as number[] };
    }
    const drawn = planSignals(planned, signals.now, signals.before, signals.vens, nowMs, span.tMin, span.tMax);
    const lines = drawn.lines.filter((l) => !hiddenSignals?.has(l.toggle));
    const valuesOf = (axis: "price" | "kw") =>
      drawn.rows.flatMap((r) =>
        lines.filter((l) => l.axis === axis).map((l) => r.values?.[l.key]).filter((v): v is number => typeof v === "number"),
      );
    // The kW axis fits the plan, not the limits: a fleet limit far above the plan would flatten it
    // to a few pixels. A limit outside the plan's range is cut off at the plot's edge.
    return { rows: drawn.rows, ...span, values, lines, prices: valuesOf("price") };
  }, [plan, reference, nowMs, quantity, window, signals, hiddenSignals]);
  const declared = QUANTITIES[quantity];

  if (rows.length === 0) {
    return (
      <EmptyState
        message="No VEN has published a plan yet."
        testId="fleet-plan-empty"
        height={CELL_CHART_HEIGHT}
      />
    );
  }

  const drawn = SERIES.filter((s) => !s.reference || rows.some((r) => r.values?.[s.key] != null));
  const series: TimeSeriesSeriesSpec[] = drawn.map(({ key, color, reference: isReference }) => ({
    key,
    axisId: AXIS_ID,
    dataKey: (row) => row.values?.[key] ?? null,
    color,
    type: declared.type,
    // Within a plan's horizon a missing point is a different grid, not a gap; past the horizon
    // there are no later points to bridge to.
    connectNulls: true,
    ...(isReference ? { strokeOpacity: 0.45, strokeDasharray: "5 5" } : {}),
    formatter: declared.format,
  }));
  // Faint, never a filled area: the signals are background to the plan. Solid for the plan now,
  // dashed for the plan before.
  for (const l of lines) {
    series.push({
      key: l.key,
      axisId: l.axis === "price" ? PRICE_AXIS_ID : AXIS_ID,
      dataKey: (row) => row.values?.[l.key] ?? null,
      color: l.color,
      type: "stepAfter",
      connectNulls: true,
      strokeWidth: 1.2,
      strokeOpacity: l.plan === "now" ? 0.5 : 0.35,
      ...(l.plan === "before" ? { strokeDasharray: "4 4" } : {}),
      formatter: l.axis === "price" ? (v: number) => `${v.toFixed(3)} €/kWh` : (v: number) => `${v.toFixed(1)} kW`,
    });
  }

  return (
    <Stack spacing={1}>
      <ToggleButtonGroup
        exclusive
        size="small"
        value={quantity}
        onChange={(_, next: PlanQuantity | null) => next && setQuantity(next)}
        aria-label="Plan quantity"
        data-testid="fleet-plan-quantity"
      >
        {(Object.keys(QUANTITIES) as PlanQuantity[]).map((q) => (
          <ToggleButton key={q} value={q}>
            {QUANTITIES[q].label}
          </ToggleButton>
        ))}
      </ToggleButtonGroup>
      <TimeSeriesChart
        data={rows}
        tMin={tMin}
        tMax={tMax}
        axes={[
          {
            id: AXIS_ID,
            unit: declared.unit,
            width: FLEET_AXIS_WIDTH,
            domain: minSpanDomain(values, 1),
            clip: true,
          },
          ...(prices.length > 0
            ? [
                {
                  id: PRICE_AXIS_ID,
                  orientation: "right" as const,
                  unit: TARIFF_AXIS.unit,
                  width: FLEET_AXIS_WIDTH,
                  domain: TARIFF_AXIS.domain(prices),
                },
              ]
            : []),
        ]}
        series={series}
        nowMs={nowMs}
        referenceAxisId={AXIS_ID}
        xAxisTicks={fleetChartTicks(tMin, tMax, tickMinutes)}
        xAxisInterval={FLEET_TICK_INTERVAL}
        height={height}
        xAxisTickFormatter={localTimeTick}
        interactiveLegend
        backgroundAreas={selectionShading(AXIS_ID, highlights)}
        onCursorRange={onCursorRange}
        testId="fleet-plan-chart"
      />
    </Stack>
  );
}
