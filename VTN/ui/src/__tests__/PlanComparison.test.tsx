import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { PlanComparison } from "../components/PlanComparison";
import type { FleetPlan, FleetPlanPoint } from "../api/types";

const PUBLISHED = Date.parse("2026-10-18T10:00:00Z");
const STEP = 3600;

const point = (i: number, importKw: number, exportKw = 0): FleetPlanPoint => ({
  ts: new Date(PUBLISHED + i * STEP * 1000).toISOString(),
  netImportKw: importKw,
  netExportKw: exportKw,
  contributingVens: 2,
});

const plan = (points: FleetPlanPoint[], over: Partial<FleetPlan> = {}): FleetPlan => ({
  at: new Date(PUBLISHED).toISOString(),
  stepSeconds: STEP,
  points,
  plans: [],
  vensWithoutPlan: [],
  ...over,
});

const after = new Date(PUBLISHED + 60_000).toISOString();
const before = new Date(PUBLISHED - 3_600_000).toISOString();

const queries: Record<string, { data?: FleetPlan; isError?: boolean; isPlaceholderData?: boolean }> = {};
const askedFor: (string | undefined)[] = [];
const changes: unknown[] = [];
const signalsAsOf: (string | undefined)[] = [];
vi.mock("../api/hooks", () => ({
  usePlannedSignals: (_ahead: number, at?: string) => {
    signalsAsOf.push(at);
    return {};
  },
  useFleetPlan: (at?: string, _enabled?: boolean, change?: unknown) => {
    askedFor.push(at);
    if (change) changes.push(change);
    return queries[at ? "reference" : "result"] ?? {};
  },
}));
vi.mock("../components/FleetPlanChart", () => ({
  FleetPlanChart: ({ plan, reference }: { plan: FleetPlan; reference?: FleetPlan }) => (
    <div data-testid="plan-chart-stub" data-ref={reference ? "yes" : "no"} data-points={plan.points.length} />
  ),
}));

function show(targets: string[] = [], what?: string, eventId?: string) {
  render(
    <PlanComparison
      changedAt={new Date(PUBLISHED).toISOString()}
      what={what}
      targets={targets}
      eventId={eventId}
      nowMs={PUBLISHED + 600_000}
    />,
  );
}

describe("PlanComparison", () => {
  beforeEach(() => {
    askedFor.length = 0;
    signalsAsOf.length = 0;
    changes.length = 0;
    for (const k of Object.keys(queries)) delete queries[k];
    queries.reference = {
      data: plan([point(0, 4), point(1, 8), point(2, 4)], {
        plans: [
          { venName: "ven-1", planId: "a", createdAt: before },
          { venName: "ven-2", planId: "b", createdAt: before },
        ],
      }),
    };
    queries.result = {
      data: plan([point(0, 4), point(1, 4, 2), point(2, 4)], {
        plans: [
          { venName: "ven-1", planId: "c", createdAt: after },
          { venName: "ven-2", planId: "d", createdAt: after },
        ],
        replanProgress: { replanned: 2, total: 2, settled: true, pending: [], replannedVens: [{ venName: "ven-1", adoptedAt: "2026-10-20T10:01:00Z" }, { venName: "ven-2", adoptedAt: "2026-10-20T10:02:00Z" }], label: "2 of 2 VENs replanned" },
      }),
    };
  });

  it("asks the BFF for the replan progress of the change, with its event and targets", () => {
    show(["ven-1"], undefined, "ev-7");
    expect(changes).toContainEqual({ since: new Date(PUBLISHED).toISOString(), eventId: "ev-7", vens: ["ven-1"] });
  });

  it("names the change it compares around, so an objective switch does not read as a publish", () => {
    show([], "the objective switch");
    expect(screen.getByText(/just before the objective switch at/)).toBeVisible();
  });

  it("asks for the plan as of one second before the publish, and for now", () => {
    show();
    expect(askedFor).toContain(new Date(PUBLISHED - 1000).toISOString());
    expect(askedFor).toContain(undefined);
  });

  it("reads the signals each plan was made with: as of just before the change, and now", () => {
    show();
    expect(signalsAsOf).toContain(new Date(PUBLISHED - 1000).toISOString());
    expect(signalsAsOf).toContain(undefined);
  });

  it("PlanComparison_fills_the_progress_chips_from_the_left_in_finishing_order", () => {
    queries.result.data = plan([point(0, 4)], {
      replanProgress: {
        replanned: 2,
        total: 3,
        settled: false,
        pending: ["ven-1"],
        replannedVens: [
          { venName: "ven-3", adoptedAt: "2026-10-18T10:01:00Z" },
          { venName: "ven-2", adoptedAt: "2026-10-18T10:02:00Z" },
        ],
        label: "2 of 3 VENs replanned",
      },
    });
    show();
    const chips = screen.getAllByTestId(/^replan-chip-/);
    expect(chips.map((c) => [c.textContent, c.dataset.done])).toEqual([
      ["ven-3", "true"],
      ["ven-2", "true"],
      ["ven-1", "false"],
    ]);
    expect(screen.getByTestId("plan-replan-progress")).toHaveTextContent("2 / 3");
  });

  it("PlanComparison_keeps_the_plans_and_the_bar_when_a_refresh_fails", () => {
    queries.result.isError = true;
    show();
    expect(screen.queryByTestId("plan-comparison-unavailable")).toBeNull();
    expect(screen.getByTestId("plan-chart-stub")).toBeInTheDocument();
    expect(screen.getByTestId("plan-replan-progress")).toHaveTextContent("2 / 2");
  });

  it("PlanComparison_right_after_a_new_publish_keeps_the_previous_plans_and_empties_the_bar", () => {
    // The hooks hand back the previous change's answer while the new one loads.
    queries.result.isPlaceholderData = true;
    show();
    expect(screen.getByTestId("plan-chart-stub")).toBeInTheDocument();
    expect(screen.getByTestId("plan-replan-progress")).toHaveTextContent("0 / 2");
    expect(screen.getAllByTestId(/^replan-chip-/).map((c) => c.dataset.done)).toEqual(["false", "false"]);
  });

  it("draws the result with the reference behind it", () => {
    show();
    expect(screen.getByTestId("plan-chart-stub")).toHaveAttribute("data-ref", "yes");
  });

  it("states the change in planned energy and peak, import and export apart", () => {
    show();
    expect(screen.getByTestId("plan-delta-import-energy")).toHaveTextContent("Import 12.0 kWh was 16.0, −4.0");
    expect(screen.getByTestId("plan-delta-import-peak")).toHaveTextContent("Peak import 4.0 kW was 8.0, −4.0");
    expect(screen.getByTestId("plan-delta-export-energy")).toHaveTextContent("+2.0");
  });

  it("names the missing part when there was no plan before the publish", () => {
    queries.reference = { data: plan([], { vensWithoutPlan: ["ven-1", "ven-2"] }) };
    show();
    expect(screen.getByTestId("plan-comparison-no-reference")).toHaveTextContent("ven-1");
    expect(screen.queryByTestId("plan-delta-import-peak")).toBeNull();
  });

  it("says there is nothing to compare when the store is not connected", () => {
    queries.reference = { isError: true };
    show();
    expect(screen.getByTestId("plan-comparison-unavailable")).toHaveTextContent(
      "telemetry store is not connected",
    );
  });

  it("waits quietly while the plans load", () => {
    queries.reference = {};
    show();
    expect(screen.getByTestId("plan-comparison-loading")).toBeVisible();
  });
});
