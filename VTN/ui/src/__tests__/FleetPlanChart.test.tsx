import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FleetPlanChart } from "../components/FleetPlanChart";
import {
  PLANNED_EXPORT_KEY,
  PLANNED_IMPORT_KEY,
  REFERENCE_EXPORT_KEY,
  REFERENCE_IMPORT_KEY,
  planRows,
} from "../utils/fleetPlan";
import type { FleetPlan, FleetSignals } from "../api/types";

const chartProps: Record<string, unknown>[] = [];
vi.mock("@lab/ui/TimeSeriesChart", () => ({
  TimeSeriesChart: (props: Record<string, unknown>) => {
    chartProps.push(props);
    return null;
  },
}));

const T0 = Date.parse("2026-10-18T10:00:00Z");

function plan(over: Partial<FleetPlan> = {}): FleetPlan {
  return {
    at: new Date(T0).toISOString(),
    stepSeconds: 300,
    points: [
      { ts: new Date(T0).toISOString(), netImportKw: 4, netExportKw: 0, contributingVens: 2 },
      { ts: new Date(T0 + 300_000).toISOString(), netImportKw: 0, netExportKw: 1.5, contributingVens: 2 },
    ],
    plans: [],
    vensWithoutPlan: [],
    ...over,
  };
}

describe("planRows", () => {
  it("puts import and export in the same row, as one array", () => {
    const rows = planRows(plan());
    expect(rows).toHaveLength(2);
    expect(rows[0].values).toEqual({ [PLANNED_IMPORT_KEY]: 4, [PLANNED_EXPORT_KEY]: 0 });
    expect(rows[1].ts).toBe(T0 + 300_000);
  });
});

describe("planRows by quantity", () => {
  it("accumulated energy starts at zero and rises by each slot's kWh, at the slot's end", () => {
    // 4 kW import for 5 minutes, then 1.5 kW export for 5 minutes.
    const rows = planRows(plan(), undefined, "energy");
    expect(rows.map((r) => r.ts)).toEqual([T0, T0 + 300_000, T0 + 600_000]);
    expect(rows[0].values).toEqual({ [PLANNED_IMPORT_KEY]: 0, [PLANNED_EXPORT_KEY]: 0 });
    expect(rows[1].values?.[PLANNED_IMPORT_KEY]).toBeCloseTo(4 / 12);
    expect(rows[2].values?.[PLANNED_EXPORT_KEY]).toBeCloseTo(1.5 / 12);
    expect(rows[2].values?.[PLANNED_IMPORT_KEY]).toBeCloseTo(4 / 12);
  });

  it("starts both curves at zero at the start of the window both plans cover", () => {
    const earlier = plan({
      points: [
        { ts: new Date(T0 - 300_000).toISOString(), netImportKw: 12, netExportKw: 0, contributingVens: 2 },
        ...plan().points,
      ],
    });
    const rows = planRows(plan(), earlier, "energy");
    expect(rows[0].ts).toBe(T0);
    expect(rows[0].values).toEqual({
      [PLANNED_IMPORT_KEY]: 0,
      [PLANNED_EXPORT_KEY]: 0,
      [REFERENCE_IMPORT_KEY]: 0,
      [REFERENCE_EXPORT_KEY]: 0,
    });
  });
});

describe("FleetPlanChart", () => {
  beforeEach(() => {
    chartProps.length = 0;
  });

  it("draws planned import and planned export as separate step series in kW", () => {
    render(<FleetPlanChart plan={plan()} nowMs={T0} />);
    fireEvent.click(screen.getByRole("button", { name: "Power" }));
    const props = chartProps[chartProps.length - 1];
    const series = props.series as { key: string; type?: string }[];
    expect(series.map((s) => s.key)).toEqual([PLANNED_IMPORT_KEY, PLANNED_EXPORT_KEY]);
    expect(series.every((s) => s.type === "stepAfter")).toBe(true);
    expect((props.axes as { unit: string }[])[0].unit).toBe(" kW");
  });

  // Operator decision 2026-12-29: the plan opens on power, the quantity the tariffs above it act on.
  it("opens on the planned power in kW", () => {
    render(<FleetPlanChart plan={plan()} nowMs={T0} />);
    const series = chartProps[0].series as { key: string; type?: string }[];
    expect(series.map((s) => s.key)).toEqual([PLANNED_IMPORT_KEY, PLANNED_EXPORT_KEY]);
    expect(series.every((s) => s.type === "stepAfter")).toBe(true);
    expect((chartProps[0].axes as { unit: string }[])[0].unit).toBe(" kW");
  });

  // The Fleet page draws the planned tariffs above this chart; both must span the same time.
  it("spans the window it is given, in both quantities", () => {
    const window = { tMin: T0 + 60_000, tMax: T0 + 48 * 3_600_000 };
    render(<FleetPlanChart plan={plan()} nowMs={T0} window={window} />);
    expect(chartProps[0]).toMatchObject(window);
    fireEvent.click(screen.getByRole("button", { name: "Power" }));
    expect(chartProps[chartProps.length - 1]).toMatchObject(window);
  });

  it("spans the plan, to the end of its last slot", () => {
    render(<FleetPlanChart plan={plan()} nowMs={T0} />);
    expect(chartProps[0].tMin).toBe(T0);
    expect(chartProps[0].tMax).toBe(T0 + 300_000 + 300_000);
  });

  it("draws the plan from before a publish faint behind the current one", () => {
    const before = plan({
      points: [{ ts: new Date(T0).toISOString(), netImportKw: 9, netExportKw: 0, contributingVens: 2 }],
    });
    render(<FleetPlanChart plan={plan()} reference={before} nowMs={T0} />);
    fireEvent.click(screen.getByRole("button", { name: "Power" }));
    const props = chartProps[chartProps.length - 1];
    const series = props.series as {
      key: string;
      strokeOpacity?: number;
      strokeDasharray?: string;
    }[];
    expect(series.map((s) => s.key)).toEqual([
      PLANNED_IMPORT_KEY,
      PLANNED_EXPORT_KEY,
      REFERENCE_IMPORT_KEY,
      REFERENCE_EXPORT_KEY,
    ]);
    expect(series[0].strokeOpacity).toBeUndefined();
    expect(series[2].strokeOpacity).toBeLessThan(1);
    expect(series[2].strokeDasharray).toBeTruthy();
    // The reference's value is in the same row as the current plan's.
    const first = (props.data as { values: Record<string, number> }[])[0].values;
    expect(first[REFERENCE_IMPORT_KEY]).toBe(9);
    expect(first[PLANNED_IMPORT_KEY]).toBe(4);
  });

  it("does not add reference series when the reference has no plan", () => {
    render(<FleetPlanChart plan={plan()} reference={plan({ points: [] })} nowMs={T0} />);
    expect((chartProps[0].series as unknown[]).length).toBe(2);
  });

  it("spans both plans when they cover different times", () => {
    const before = plan({
      points: [
        { ts: new Date(T0 - 600_000).toISOString(), netImportKw: 1, netExportKw: 0, contributingVens: 1 },
      ],
    });
    render(<FleetPlanChart plan={plan()} reference={before} nowMs={T0} />);
    expect(chartProps[0].tMin).toBe(T0 - 600_000);
    expect(chartProps[0].tMax).toBe(T0 + 600_000);
  });

  it("FleetPlanChart_fits_the_kW_axis_to_the_plan_and_clips_a_limit_far_above_it", () => {
    // A fleet limit of 600 kW over a plan of 4 kW would flatten the plan to a few pixels.
    const limit: FleetSignals = {
      from: new Date(T0).toISOString(),
      to: new Date(T0 + 600_000).toISOString(),
      vens: [
        {
          venName: "ven-1",
          bands: [
            {
              from: new Date(T0).toISOString(),
              to: new Date(T0 + 600_000).toISOString(),
              eventID: "lim",
              eventName: "lim",
              payloadType: "IMPORT_CAPACITY_LIMIT",
              value: 600,
            },
          ],
        },
      ],
      rejectedEvents: 0,
    };
    render(<FleetPlanChart plan={plan()} nowMs={T0} signals={{ now: limit, vens: [] }} />);
    const props = chartProps[chartProps.length - 1];
    // The limit is still drawn (faint, cut off at the plot's edge) ...
    expect((props.series as { key: string }[]).map((x) => x.key)).toContain("Import limit (sum)");
    // ... but the axis spans the plan: 4 kW import, 1.5 kW export.
    const [axis] = props.axes as { domain: [number, number]; clip?: boolean }[];
    expect(axis.domain[1]).toBeLessThan(10);
    expect(axis.clip).toBe(true);
  });

  it("says so, rather than draw an empty chart, when no VEN has a plan", () => {
    render(<FleetPlanChart plan={plan({ points: [] })} nowMs={T0} />);
    expect(screen.getByTestId("fleet-plan-empty")).toBeVisible();
    expect(chartProps).toHaveLength(0);
  });
});
