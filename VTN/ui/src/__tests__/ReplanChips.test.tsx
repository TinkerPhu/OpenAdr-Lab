import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { ReplanProgress } from "../api/types";
import { ReplanChips, startedOver } from "../components/ReplanChips";

const progress: ReplanProgress = {
  replanned: 2,
  total: 5,
  settled: false,
  pending: ["ven-10", "ven-2", "ven-1"],
  replannedVens: [
    { venName: "ven-20", adoptedAt: "2027-01-01T09:36:00Z" },
    { venName: "ven-3", adoptedAt: "2027-01-01T09:37:00Z" },
  ],
  label: "2 of 5 VENs replanned",
};
const chips = () => screen.getAllByTestId(/^replan-chip-/).map((c) => c.textContent);

describe("ReplanChips", () => {
  it("ReplanChips_fills_from_the_left_in_finishing_order_and_lists_the_rest_by_number", () => {
    render(<ReplanChips progress={progress} />);
    expect(chips()).toEqual(["ven-20", "ven-3", "ven-1", "ven-2", "ven-10"]);
  });

  it("startedOver_empties_the_bar_and_keeps_every_VEN_in_number_order", () => {
    const p = startedOver(progress);
    expect([p.replanned, p.total, p.settled]).toEqual([0, 5, false]);
    render(<ReplanChips progress={p} />);
    expect(chips()).toEqual(["ven-1", "ven-2", "ven-3", "ven-10", "ven-20"]);
    expect(screen.getAllByTestId(/^replan-chip-/).every((c) => c.dataset.done === "false")).toBe(true);
    expect(screen.getByTestId("plan-replan-progress")).toHaveTextContent("0 / 5");
  });
});
