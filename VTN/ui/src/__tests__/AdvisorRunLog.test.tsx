import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AdvisorRunLog } from "../components/AdvisorRunLog";
import type { AdvisorRunSummary } from "../api/types";

let runs: AdvisorRunSummary[] = [];
vi.mock("../api/hooks", () => ({
  useSteeringRuns: () => ({ data: runs, isError: false }),
}));
vi.mock("../api/bffContext", () => ({
  useBffContext: () => ({ api: { steeringRunCsvUrl: (id: number) => `/api/steering/runs/${id}/csv` } }),
}));

describe("AdvisorRunLog", () => {
  it("lists each kept run with its gap before and after and a CSV link", () => {
    runs = [
      {
        id: 12,
        createdAt: "2026-12-28T10:00:00Z",
        state: "done",
        stopReason: "target_reached",
        vens: ["ven-4"],
        frozen: true,
        strategy: "both",
        rounds: 3,
        lastUnservedKwh: 2.5,
        baselineGapKw: 8,
        lastGapKw: 1.2,
      },
    ];
    render(<AdvisorRunLog />);
    const row = screen.getByTestId("advisor-run-log-12");
    expect(row).toHaveTextContent("8.0 kW → 1.2 kW");
    expect(row).toHaveTextContent("frozen");
    expect(row).toHaveTextContent("2.5 kWh");
    expect(screen.getByTestId("advisor-run-log-12-strategy")).toHaveTextContent("Prices and import limits");
    expect(screen.getByTestId("advisor-run-csv-12")).toHaveAttribute("href", "/api/steering/runs/12/csv");
  });

  it("says when no run is kept yet", () => {
    runs = [];
    render(<AdvisorRunLog />);
    expect(screen.getByTestId("advisor-run-log-empty")).toBeVisible();
  });
});
