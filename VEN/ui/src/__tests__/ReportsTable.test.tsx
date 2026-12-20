/**
 * The reports list both UIs render (R-155): the shared columns, the page's own
 * columns after them, search across the identifying fields, and the JSON view
 * on row click.
 */
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, it, expect } from "vitest";
import { ReportsTable, reportMatches, type ReportRow } from "@lab/ui/ReportsTable";

const reports: ReportRow[] = [
  { id: "r1", clientName: "ven-1", reportName: "power-report", clientID: "c-1", eventID: "e1", createdDateTime: "2026-01-01" },
  { id: "r2", clientName: "ven-2", reportName: null, clientID: null, eventID: "e2", createdDateTime: null },
];

describe("reportMatches", () => {
  it("reportMatches_finds_the_query_in_any_identifying_field_ignoring_case", () => {
    expect(reportMatches(reports[0], "POWER")).toBe(true);
    expect(reportMatches(reports[0], "c-1")).toBe(true);
    expect(reportMatches(reports[0], "e1")).toBe(true);
    expect(reportMatches(reports[1], "power")).toBe(false);
  });
});

describe("ReportsTable", () => {
  it("ReportsTable_draws_the_page_columns_after_the_shared_ones", () => {
    render(
      <ReportsTable
        reports={reports}
        extraColumns={[{ header: "Status", cell: (r) => `status-${r.id}` }]}
      />,
    );
    const headers = within(screen.getByTestId("reports-table")).getAllByRole("columnheader").map((h) => h.textContent);
    expect(headers).toEqual(["Client Name", "Report Name", "Client ID", "Event ID", "Created", "Status"]);
    expect(within(screen.getByTestId("report-row-r1")).getByText("status-r1")).toBeVisible();
    expect(within(screen.getByTestId("report-row-r2")).getAllByText("—")).toHaveLength(3);
  });

  it("ReportsTable_search_filters_rows_and_shows_the_empty_row_across_all_columns", async () => {
    render(<ReportsTable reports={reports} extraColumns={[{ header: "Actions", cell: () => null }]} />);
    await userEvent.type(screen.getByTestId("reports-search"), "ven-2");
    expect(screen.queryByTestId("report-row-r1")).toBeNull();
    expect(screen.getByTestId("report-row-r2")).toBeVisible();

    await userEvent.clear(screen.getByTestId("reports-search"));
    await userEvent.type(screen.getByTestId("reports-search"), "nothing-matches");
    expect(screen.getByTestId("reports-empty")).toHaveAttribute("colspan", "6");
  });

  it("ReportsTable_row_click_opens_the_report_json", async () => {
    render(<ReportsTable reports={reports} />);
    await userEvent.click(screen.getByTestId("report-row-r1"));
    expect(screen.getByTestId("json-dialog")).toHaveTextContent("Report: power-report");
  });
});
