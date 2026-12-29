import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { TargetEditor } from "../components/TargetEditor";
import type { GapRow, SteeringGapResponse } from "../api/types";

const H = (h: number) => `2026-12-24T${String(h).padStart(2, "0")}:00:00.000Z`;
const row = (h: number, planned: number | null, target: number, complete = true): GapRow => ({
  start: H(h),
  end: H(h + 1),
  targetKw: target,
  plannedKw: planned,
  gapKw: planned === null ? null : planned - target,
  contributingVens: complete ? 3 : 2,
  complete,
});

let response: SteeringGapResponse;
const save = vi.fn();
const fromPlan = vi.fn();
const gapArgs: unknown[] = [];
vi.mock("../api/hooks", () => ({
  useSteeringGap: (vens: string[]) => {
    gapArgs.push(vens);
    return { data: response, isError: false };
  },
  useSaveSteeringTarget: () => ({ mutate: save, isPending: false, error: null }),
  useSteeringTargetFromPlan: () => ({ mutate: fromPlan, error: null }),
  useSteeringFlexibility: () => ({
    data: { hours: [{ start: H(10), end: H(11), vens: [{ ven: "ven-4", plannedKw: 9, lowestKw: 2.5, highestKw: 11 }] }] },
  }),
}));
const chartRows: GapRow[][] = [];
const chartPlan: unknown[][] = [];
const chartLowest: (Map<string, number> | undefined)[] = [];
vi.mock("../components/SteeringChart", () => ({
  STEERING_AXIS_ID: "steering",
  SteeringChart: ({
    rows,
    planHours,
    window,
    lowestKw,
  }: {
    rows: GapRow[];
    planHours?: unknown[];
    window?: unknown;
    lowestKw?: Map<string, number>;
  }) => {
    chartRows.push(rows);
    chartPlan.push([planHours, window]);
    chartLowest.push(lowestKw);
    return <div data-testid="steering-chart-stub" />;
  },
}));

function given(rows: GapRow[], version = 3) {
  response = {
    target: { version, updatedAt: H(9), slots: rows.map((r) => ({ start: r.start, end: r.end, targetKw: r.targetKw })) },
    gap: {
      rows,
      meanAbsGapKw: rows.some((r) => r.complete) ? 7 : null,
      completeRows: rows.filter((r) => r.complete).length,
      steeredVens: 3,
    },
    plan: { at: H(9), stepSeconds: 900, points: [], plans: [], vensWithoutPlan: [] },
    planHours: [{ start: H(17), end: H(18), plannedKw: 50, contributingVens: 3, complete: true }],
  };
}

describe("TargetEditor", () => {
  beforeEach(() => {
    save.mockClear();
    fromPlan.mockClear();
    chartRows.length = 0;
    gapArgs.length = 0;
    given([row(17, 50, 45), row(18, 52, 40), row(23, 10, 10, false)]);
  });

  it("shows the BFF's gap per hour and its mean, and marks an incomplete hour", () => {
    render(<TargetEditor vens={["ven-4", "ven-5", "ven-6"]} nowMs={Date.parse(H(9))} />);
    expect(gapArgs[0]).toEqual(["ven-4", "ven-5", "ven-6"]);
    expect(screen.getByTestId("gap-value-1")).toHaveTextContent("+12.0 kW");
    expect(screen.getByTestId("gap-incomplete-2")).toHaveTextContent("2 of 3 VENs");
    expect(screen.getByTestId("target-mean-gap")).toHaveTextContent("Mean gap 7.0 kW over 2 complete hours");
  });

  it("nudging one hour moves only that hour by the step and saves over the version it started from", () => {
    render(<TargetEditor vens={[]} nowMs={Date.parse(H(9))} />);
    fireEvent.click(screen.getByTestId("target-up-1"));
    expect(screen.getByTestId("target-value-1")).toHaveTextContent("45.0 kW");
    expect(screen.getByTestId("target-value-0")).toHaveTextContent("45.0 kW");
    // The gap is the BFF's, measured on the saved target: until saved, it is not guessed.
    expect(screen.getByTestId("gap-value-1")).toHaveTextContent("—");
    expect(screen.getByTestId("target-mean-gap")).toHaveTextContent("Unsaved changes");
    fireEvent.click(screen.getByTestId("target-save"));
    expect(save.mock.calls[0][0]).toEqual({
      expectedVersion: 3,
      slots: [
        { start: H(17), end: H(18), targetKw: 45 },
        { start: H(18), end: H(19), targetKw: 45 },
        { start: H(23), end: H(24), targetKw: 10 },
      ],
    });
  });

  it("the step control changes how far one press moves", () => {
    render(<TargetEditor vens={[]} nowMs={Date.parse(H(9))} />);
    fireEvent.mouseDown(screen.getByRole("combobox", { name: "Step" }));
    fireEvent.click(screen.getByRole("option", { name: "1 kW" }));
    fireEvent.click(screen.getByTestId("target-down-0"));
    expect(screen.getByTestId("target-value-0")).toHaveTextContent("44.0 kW");
  });

  it("starts a target from the plan for the steered VENs", () => {
    render(<TargetEditor vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    fireEvent.click(screen.getByTestId("target-from-plan"));
    expect(fromPlan).toHaveBeenCalledWith({
      expectedVersion: 3,
      hours: 48,
      vens: ["ven-4"],
      shape: { kind: "plan" },
    });
  });

  it("starts a flattened or a capped target from the plan", () => {
    render(<TargetEditor vens={["ven-4"]} nowMs={Date.parse(H(9))} />);
    fireEvent.click(screen.getByTestId("target-flatten"));
    expect(fromPlan.mock.calls[0][0]).toMatchObject({ hours: 48, shape: { kind: "flatten" } });
    expect(screen.getByTestId("target-cap")).toBeDisabled();
    fireEvent.change(screen.getByTestId("target-cap-kw"), { target: { value: "40" } });
    fireEvent.click(screen.getByTestId("target-cap"));
    expect(fromPlan.mock.calls[1][0]).toMatchObject({ hours: 48, shape: { kind: "cap", capKw: 40 } });
  });

  it("hands the chart the plan of the next hours and the cockpit window, also with no target", () => {
    given([]);
    const window = { tMin: Date.parse(H(9)), tMax: Date.parse(H(9)) + 48 * 3_600_000 };
    render(<TargetEditor vens={[]} nowMs={Date.parse(H(9))} window={window} />);
    expect(screen.getByTestId("steering-chart-stub")).toBeInTheDocument();
    expect(chartPlan[chartPlan.length - 1]).toEqual([response.planHours, window]);
    expect([...(chartLowest[chartLowest.length - 1] ?? [])]).toEqual([[H(10), 2.5]]);
  });

  // Operator decision 2026-12-29: with no target stored, the editor opens on the plan as a draft.
  it("opens on the plan as an unsaved target while none is stored, and saves it only on Save", () => {
    given([]);
    response.draftTarget = [
      { start: H(17), end: H(18), targetKw: 50 },
      { start: H(18), end: H(19), targetKw: 0 },
    ];
    render(<TargetEditor vens={[]} nowMs={Date.parse(H(9))} />);
    expect(screen.getByTestId("target-value-0")).toHaveTextContent("50.0 kW");
    // The plan of the hour beside the draft, from planHours; no gap until it is measured.
    expect(screen.getByText("50.0 kW", { selector: "td" })).toBeInTheDocument();
    expect(screen.getByTestId("gap-value-0")).toHaveTextContent("—");
    expect(screen.getByTestId("target-mean-gap")).toHaveTextContent("No target is saved");
    expect(screen.getByTestId("target-discard")).toBeDisabled();
    expect(save).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId("target-down-0"));
    expect(screen.getByTestId("target-value-0")).toHaveTextContent("45.0 kW");
    expect(screen.getByTestId("target-mean-gap")).toHaveTextContent("Unsaved changes");
    fireEvent.click(screen.getByTestId("target-discard"));
    expect(screen.getByTestId("target-value-0")).toHaveTextContent("50.0 kW");

    fireEvent.click(screen.getByTestId("target-save"));
    expect(save.mock.calls[0][0]).toEqual({ expectedVersion: 3, slots: response.draftTarget });
  });

  it("says there is nothing to drag when no target is stored and no plan gives a draft", () => {
    given([]);
    render(<TargetEditor vens={[]} nowMs={Date.parse(H(9))} />);
    expect(screen.getByTestId("target-nothing-to-drag")).toBeInTheDocument();
    expect(screen.getByTestId("target-save")).toBeDisabled();
  });

  it("clears the target by saving an empty curve", () => {
    render(<TargetEditor vens={[]} nowMs={Date.parse(H(9))} />);
    fireEvent.click(screen.getByTestId("target-clear"));
    expect(save.mock.calls[0][0]).toEqual({ expectedVersion: 3, slots: [] });
  });
});
