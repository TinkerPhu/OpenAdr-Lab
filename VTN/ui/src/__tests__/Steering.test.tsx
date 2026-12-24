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
}));
const seen: Record<string, unknown[]> = { objective: [], target: [], workbench: [] };
const last = (k: string) => seen[k][seen[k].length - 1];
vi.mock("../components/ObjectiveControl", () => ({
  ObjectiveControl: (p: { selected: string[] }) => {
    seen.objective.push(p.selected);
    return <div data-testid="objective-stub" />;
  },
}));
vi.mock("../components/TargetEditor", () => ({
  TargetEditor: (p: { vens: string[] }) => {
    seen.target.push(p.vens);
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
  SignalWorkbench: (p: { kind: { id: string }; idPrefix: string }) => {
    seen.workbench.push([p.kind.id, p.idPrefix]);
    return <div data-testid={`${p.idPrefix}-stub`} />;
  },
}));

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
    expect(seen.workbench).toContainEqual(["tariff", "steer-tariff"]);
    expect(seen.workbench).toContainEqual(["limit", "steer-limit"]);
  });
});
