import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SteeringPage } from "../pages/Steering";

const vens = ["ven-4", "ven-5", "ven-6"].map((venName) => ({
  venName,
  netPowerKw: 1,
  state: "online",
  receivedAt: "2026-12-24T09:00:00Z",
}));
vi.mock("../api/hooks", () => ({
  useFleetPower: () => ({ data: { vens, fleet: {} }, isError: false }),
  usePlanAccuracy: () => ({ data: undefined }),
  useAssumedTariffs: () => ({ data: undefined }),
  useFleetSignals: (back: number, ahead: number) => {
    seen.signalsQuery.push([back, ahead]);
    return { data: undefined };
  },
}));
const seen: Record<string, unknown[]> = {
  objective: [],
  target: [],
  workbench: [],
  signalChart: [],
  signalsQuery: [],
  window: [],
};
const last = (k: string) => seen[k][seen[k].length - 1];
vi.mock("../components/ObjectiveControl", () => ({
  ObjectiveControl: (p: { selected: string[] }) => {
    seen.objective.push(p.selected);
    return <div data-testid="objective-stub" />;
  },
}));
vi.mock("../components/AdvisorRunLog", () => ({
  AdvisorRunLog: () => <div data-testid="run-log-stub" />,
}));
vi.mock("../components/TargetEditor", () => ({
  TargetEditor: (p: { vens: string[]; window?: unknown; tickMinutes?: number }) => {
    seen.target.push(p.vens);
    seen.window.push([p.window, p.tickMinutes]);
    return <div data-testid="target-stub" />;
  },
}));
vi.mock("../components/AdvisorPanel", () => ({
  AdvisorPanel: (p: { vens: string[] }) => {
    seen.target.push(p.vens);
    return <div data-testid="advisor-stub" />;
  },
}));
vi.mock("../components/SignalWorkbench", () => ({
  SignalWorkbench: (p: { kind: { id: string }; idPrefix: string; window?: unknown }) => {
    seen.workbench.push([p.kind.id, p.idPrefix, p.window]);
    return <div data-testid={`${p.idPrefix}-stub`} />;
  },
}));
vi.mock("../components/FleetSignalChart", () => ({
  FleetSignalChart: (p: { kind: { id: string }; windowMinutes: number; aheadMinutes: number; tickMinutes: number }) => {
    seen.signalChart.push([p.kind.id, p.windowMinutes, p.aheadMinutes, p.tickMinutes]);
    return <div data-testid={`cockpit-${p.kind.id}-stub`} />;
  },
}));
const kindAndId = () => seen.workbench.map((w) => (w as unknown[]).slice(0, 2));

describe("SteeringPage", () => {
  it("hands the ticked VENs to the objective control and the target", () => {
    render(<SteeringPage />);
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("All 3 VENs");
    fireEvent.click(screen.getByTestId("ven-pick-ven-5"));
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("1 of 3 VENs");
    expect(last("objective")).toEqual(["ven-5"]);
    expect(last("target")).toEqual(["ven-5"]);
    fireEvent.click(screen.getByTestId("ven-picker-all"));
    expect(last("target")).toEqual([]);
  });

  it("puts a tariff and a limits workbench on the page, told apart by their ids", () => {
    render(<SteeringPage />);
    expect(kindAndId()).toContainEqual(["tariff", "steer-tariff"]);
    expect(kindAndId()).toContainEqual(["limit", "steer-limit"]);
  });

  it("draws the live tariff, the limits and the plan against the target on one window of the next 48 h", () => {
    seen.signalChart.length = 0;
    seen.window.length = 0;
    seen.workbench.length = 0;
    render(<SteeringPage />);
    expect(seen.signalsQuery).toContainEqual([0, 48 * 60]);
    expect(seen.signalChart).toContainEqual(["tariff", 0, 48 * 60, 360]);
    expect(seen.signalChart).toContainEqual(["limit", 0, 48 * 60, 360]);
    const [window, tick] = seen.window[seen.window.length - 1] as [{ tMin: number; tMax: number }, number];
    expect(window.tMax - window.tMin).toBe(48 * 3_600_000);
    expect(tick).toBe(360);
    // The editors look the same 48 h ahead and no hours back.
    expect(seen.workbench.length).toBeGreaterThan(0);
    for (const w of seen.workbench) {
      expect((w as unknown[])[2]).toEqual({ backMinutes: 0, aheadMinutes: 48 * 60, tickMinutes: 360 });
    }
  });
});
