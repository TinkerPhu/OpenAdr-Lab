/** The events list both UIs render (lab-ui EventsTable, R-155). */
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, it, expect, vi } from "vitest";
import { EventsTable, type EventRow } from "@lab/ui/EventsTable";

const events: EventRow[] = [
  { id: "e1", eventName: "Evening peak", programID: "p1", priority: 2, intervalPeriod: { start: "2026-12-21T17:00:00Z" }, createdDateTime: "2026-12-20" },
  { id: "e2", eventName: null, programID: "p-unknown", priority: null, intervalPeriod: null, createdDateTime: null },
];
const names = new Map([["p1", "Peak Shaving"]]);

describe("EventsTable", () => {
  it("EventsTable_places_detail_columns_after_priority_and_end_columns_last", () => {
    render(
      <EventsTable
        events={events}
        programNames={names}
        onSelect={() => {}}
        detailColumns={[{ header: "Status", cell: (e) => `s-${e.id}` }]}
        endColumns={[{ header: "Actions", cell: () => null }]}
      />,
    );
    const headers = within(screen.getByTestId("events-table")).getAllByRole("columnheader").map((h) => h.textContent);
    expect(headers).toEqual(["Event Name", "Program", "Priority", "Status", "Start", "Created", "Actions"]);
    expect(within(screen.getByTestId("event-row-e1")).getByText("s-e1")).toBeVisible();
  });

  it("EventsTable_names_events_and_programs_and_falls_back_to_ids", () => {
    render(<EventsTable events={events} programNames={names} onSelect={() => {}} />);
    const first = within(screen.getByTestId("event-row-e1"));
    expect(first.getByText("Evening peak")).toBeVisible();
    expect(first.getByText("Peak Shaving")).toBeVisible();
    const second = within(screen.getByTestId("event-row-e2"));
    expect(second.getByText("e2")).toBeVisible();
    expect(second.getByText("p-unknown")).toBeVisible();
  });

  it("EventsTable_selects_the_clicked_event", async () => {
    const onSelect = vi.fn();
    render(<EventsTable events={events} programNames={names} onSelect={onSelect} />);
    await userEvent.click(screen.getByTestId("event-row-e1"));
    expect(onSelect).toHaveBeenCalledWith(events[0]);
  });

  it("EventsTable_spans_the_empty_row_across_all_columns", () => {
    render(<EventsTable events={[]} programNames={names} onSelect={() => {}} endColumns={[{ header: "Actions", cell: () => null }]} />);
    expect(screen.getByTestId("events-empty")).toHaveAttribute("colspan", "6");
  });
});
