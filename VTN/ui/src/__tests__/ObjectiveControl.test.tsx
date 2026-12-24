import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ObjectiveControl } from "../components/ObjectiveControl";
import type { FleetVenLive } from "../api/types";

const mutate = vi.fn();
let error: Error | null = null;
vi.mock("../api/hooks", () => ({
  useSetFleetObjective: () => ({ mutate, isError: error !== null, error }),
}));

const ven = (venName: string, available: string[]): FleetVenLive =>
  ({
    venName,
    netPowerKw: 1,
    state: "online",
    receivedAt: "2026-12-24T10:00:00Z",
    objective: {
      objective: "min_cost",
      source: "profile",
      set_at: null,
      profile_objective: "min_cost",
      available_objectives: available,
    },
  }) as FleetVenLive;

const FLEET = [
  ven("ven-4", ["min_cost", "opportunistic"]),
  ven("ven-5", ["min_cost", "opportunistic"]),
  ven("ven-6", ["min_cost"]),
];

describe("ObjectiveControl", () => {
  beforeEach(() => {
    mutate.mockClear();
    error = null;
  });

  it("commands only the selected group, and says so on its buttons", () => {
    render(<ObjectiveControl vens={FLEET} selected={["ven-4", "ven-5"]} />);
    fireEvent.change(screen.getByTestId("fleet-objective-select"), { target: { value: "opportunistic" } });
    expect(screen.getByTestId("fleet-objective-apply")).toHaveTextContent("Apply to 2 selected");
    fireEvent.click(screen.getByTestId("fleet-objective-apply"));
    fireEvent.click(screen.getByTestId("fleet-objective-release"));
    expect(mutate.mock.calls).toEqual([
      [{ objective: "opportunistic", vens: ["ven-4", "ven-5"] }],
      [{ objective: null, vens: ["ven-4", "ven-5"] }],
    ]);
  });

  it("offers the objectives the selected VENs declare", () => {
    render(<ObjectiveControl vens={FLEET} selected={["ven-6"]} />);
    const options = screen.getByTestId("fleet-objective-select");
    fireEvent.mouseDown(screen.getByLabelText("Fleet objective"));
    expect(screen.queryByRole("option", { name: "opportunistic" })).toBeNull();
    expect(options).toBeInTheDocument();
  });

  it("commands every VEN when none is selected", () => {
    render(<ObjectiveControl vens={FLEET} />);
    expect(screen.getByTestId("fleet-objective-release")).toHaveTextContent("Release all");
  });

  it("shows the BFF's refusal as it is", () => {
    error = new Error("VEN `ven-6` does not accept the objective `opportunistic`");
    render(<ObjectiveControl vens={FLEET} selected={["ven-6"]} />);
    expect(screen.getByTestId("fleet-objective-error")).toHaveTextContent("ven-6");
  });
});
