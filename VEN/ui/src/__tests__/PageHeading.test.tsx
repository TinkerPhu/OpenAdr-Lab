/** A page's title and last-fetch time (lab-ui PageHeading, R-155). */
import { render, screen } from "@testing-library/react";
import { describe, it, expect } from "vitest";
import { PageHeading } from "@lab/ui/PageHeading";

describe("PageHeading", () => {
  it("PageHeading_shows_title_and_fetch_time_under_ids_from_the_prefix", () => {
    const at = Date.UTC(2026, 11, 21, 9, 30);
    render(<PageHeading title="Background Tasks" id="tasks" dataUpdatedAt={at} />);
    expect(screen.getByTestId("tasks-heading")).toHaveTextContent("Background Tasks");
    expect(screen.getByTestId("tasks-last-updated")).toHaveTextContent(`Last updated: ${new Date(at).toLocaleString()}`);
  });

  it("PageHeading_names_how_the_page_refreshes_and_shows_a_dash_before_the_first_fetch", () => {
    render(<PageHeading title="Event Log" id="event-log" dataUpdatedAt={0} refresh="live" />);
    expect(screen.getByTestId("event-log-last-updated")).toHaveTextContent("Last updated: — (live)");
  });

  it("PageHeading_shows_the_description_under_the_heading", () => {
    render(
      <PageHeading title="Capacity Forecast" id="capacity-forecast" dataUpdatedAt={0}>
        <p>what it answers</p>
      </PageHeading>,
    );
    expect(screen.getByText("what it answers")).toBeVisible();
  });
});
