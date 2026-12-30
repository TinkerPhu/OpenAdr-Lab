import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { dayRuns, HourStrip, hourLabel } from "../components/HourStrip";

const hours = ["2026-12-30T22:00:00Z", "2026-12-30T23:00:00Z", "2026-12-31T00:00:00Z", "2026-12-31T00:30:00Z"];

describe("HourStrip", () => {
  it("hourLabel_gives_the_hour_and_the_minutes_only_off_the_hour", () => {
    expect(hourLabel("2026-12-30T22:00:00Z", true)).toBe("22");
    expect(hourLabel("2026-12-31T00:30:00Z", true)).toBe("00:30");
  });

  it("dayRuns_groups_consecutive_columns_by_day", () => {
    expect(dayRuns(hours.map((start) => ({ start })), true)).toEqual([
      { first: 0, span: 2, label: "12-30 UTC" },
      { first: 2, span: 2, label: "12-31 UTC" },
    ]);
  });

  it("HourStrip_lays_hours_left_to_right_and_one_row_per_quantity", () => {
    const click = vi.fn();
    render(
      <HourStrip
        utc
        testId="strip"
        columns={hours.map((start, i) => ({ start, testId: `col-${i}`, onClick: i === 1 ? click : undefined }))}
        rows={[
          { label: "Planned", testId: "row-planned", cell: (i) => `p${i}`, cellTestId: (i) => `p-${i}` },
          { label: "Gap", cell: (i) => `g${i}` },
        ]}
      />,
    );
    expect(screen.getByTestId("strip-day-0")).toHaveTextContent("12-30 UTC");
    expect(screen.getByTestId("strip-day-2")).toHaveTextContent("12-31 UTC");
    expect(screen.getByTestId("col-3")).toHaveTextContent("00:30");
    expect(screen.getByTestId("row-planned")).toHaveTextContent("Plannedp0p1p2p3");
    expect(screen.getByTestId("p-2")).toHaveTextContent("p2");
    fireEvent.click(screen.getByTestId("col-1"));
    expect(click).toHaveBeenCalledTimes(1);
  });
});
