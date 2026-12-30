import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { MemoryRouter } from "react-router-dom";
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
  useVens: () => ({
    data: [
      { id: "a", venName: "ven-4", targets: ["ven-4", "feeder-east"], createdDateTime: null },
      { id: "b", venName: "ven-5", targets: ["ven-5"], createdDateTime: null },
      { id: "c", venName: "ven-6", targets: ["ven-6", "feeder-east"], createdDateTime: null },
    ],
  }),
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
  SignalWorkbench: (p: { kind: { id: string }; idPrefix: string; window?: unknown; audience?: { targets: string[] } }) => {
    seen.workbench.push([p.kind.id, p.idPrefix, p.window, p.audience?.targets]);
    return <div data-testid={`${p.idPrefix}-stub`} />;
  },
}));
vi.mock("../components/SignalEffectCard", () => ({
  SignalEffectPicker: () => <div data-testid="effect-picker-stub" />,
}));
vi.mock("../components/FleetSignalChart", () => ({
  FleetSignalChart: (p: { kind: { id: string }; windowMinutes: number; aheadMinutes: number; tickMinutes: number }) => {
    seen.signalChart.push([p.kind.id, p.windowMinutes, p.aheadMinutes, p.tickMinutes]);
    return <div data-testid={`cockpit-${p.kind.id}-stub`} />;
  },
}));
/** The page as the app mounts it, under the router that holds its `?scope=`. */
function renderSteering(url = "/steering") {
  return render(
    <MemoryRouter initialEntries={[url]}>
      <SteeringPage />
    </MemoryRouter>,
  );
}
const kindAndId = () => seen.workbench.map((w) => (w as unknown[]).slice(0, 2));

describe("SteeringPage", () => {
  it("hands the ticked VENs to the objective control and the target", () => {
    renderSteering();
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("Whole fleet: all 3 VENs");
    fireEvent.click(screen.getByTestId("ven-pick-ven-5"));
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("1 of 3 VENs");
    expect(last("objective")).toEqual(["ven-5"]);
    expect(last("target")).toEqual(["ven-5"]);
    expect(last("workbench")).toEqual(["limit", "steer-limit", expect.anything(), ["ven-5"]]);
    fireEvent.click(screen.getByTestId("ven-picker-fleet"));
    expect(last("target")).toEqual([]);
    expect(last("workbench")).toEqual(["limit", "steer-limit", expect.anything(), []]);
  });

  it("steers a tag: its VENs to the objective and target, the tag itself to the workbenches", () => {
    renderSteering();
    fireEvent.click(screen.getByTestId("ven-picker-tag-feeder-east"));
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("Tag feeder-east: 2 VENs");
    expect(last("objective")).toEqual(["ven-4", "ven-6"]);
    expect(last("target")).toEqual(["ven-4", "ven-6"]);
    expect(last("workbench")).toEqual(["limit", "steer-limit", expect.anything(), ["feeder-east"]]);
  });

  it("opens on the scope the URL names, so a reload keeps it", () => {
    renderSteering("/steering?scope=tag:feeder-east");
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("Tag feeder-east: 2 VENs");
  });

  it("puts a tariff and a limits workbench on the page, told apart by their ids", () => {
    renderSteering();
    expect(kindAndId()).toContainEqual(["tariff", "steer-tariff"]);
    expect(kindAndId()).toContainEqual(["limit", "steer-limit"]);
  });

  it("draws the live tariff, the limits and the plan against the target on one window of the next 48 h", () => {
    seen.signalChart.length = 0;
    seen.window.length = 0;
    seen.workbench.length = 0;
    renderSteering();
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
