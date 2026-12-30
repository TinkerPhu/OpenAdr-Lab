import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { localDayLabel } from "@lab/ui/localTime";
import { dayRuns, HourStrip } from "../components/HourStrip";

const hours = ["2026-12-30T22:00:00Z", "2026-12-30T23:00:00Z", "2026-12-31T00:00:00Z", "2026-12-31T00:30:00Z"];

describe("HourStrip", () => {
  it("dayRuns_groups_consecutive_columns_by_local_day", () => {
    // Tests run in Europe/Zurich (UTC+1): 23:00Z is already midnight of the 31st there.
    expect(dayRuns(hours.map((start) => ({ start })))).toEqual([
      { first: 0, span: 1, label: localDayLabel("2026-12-30T22:00:00Z") },
      { first: 1, span: 3, label: localDayLabel("2026-12-31T00:00:00Z") },
    ]);
  });

  it("HourStrip_lays_hours_left_to_right_and_one_row_per_quantity", () => {
    const click = vi.fn();
    render(
      <HourStrip
        testId="strip"
        columns={hours.map((start, i) => ({ start, testId: `col-${i}`, onClick: i === 1 ? click : undefined }))}
        rows={[
          { label: "Planned", testId: "row-planned", cell: (i) => `p${i}`, cellTestId: (i) => `p-${i}` },
          { label: "Gap", cell: (i) => `g${i}` },
        ]}
      />,
    );
    // Local time (Europe/Zurich in tests): the hour heads read 23, 00, 01, 01:30.
    expect(screen.getByTestId("strip-day-0")).toHaveTextContent(localDayLabel("2026-12-30T22:00:00Z"));
    expect(screen.getByTestId("strip-day-1")).toHaveTextContent(localDayLabel("2026-12-31T00:00:00Z"));
    expect(screen.getByTestId("col-0")).toHaveTextContent("23");
    expect(screen.getByTestId("col-3")).toHaveTextContent("01:30");
    expect(screen.getByTestId("row-planned")).toHaveTextContent("Plannedp0p1p2p3");
    expect(screen.getByTestId("p-2")).toHaveTextContent("p2");
    fireEvent.click(screen.getByTestId("col-1"));
    expect(click).toHaveBeenCalledTimes(1);
  });
});
