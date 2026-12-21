/** The Metrics pages' shared parts (lab-ui MetricTable, R-155). */
import { render, screen, within } from "@testing-library/react";
import { describe, it, expect } from "vitest";
import { MetricTable, MetricsHeading, metricsByName } from "@lab/ui/MetricTable";
import { parsePrometheusText } from "@lab/ui/prometheus";

const TEXT = [
  'poll_success_total{vtn="a"} 3',
  "reports_sent_total 1",
  'poll_success_total{vtn="b"} 4',
].join("\n");

describe("metricsByName", () => {
  it("metricsByName_groups_series_by_name_in_first_seen_order", () => {
    const byName = metricsByName(parsePrometheusText(TEXT));
    expect(Array.from(byName.keys())).toEqual(["poll_success_total", "reports_sent_total"]);
    expect(byName.get("poll_success_total")?.map((r) => r.value)).toEqual([3, 4]);
  });
});

describe("MetricTable", () => {
  it("MetricTable_shows_one_row_per_series_with_labels_and_value", () => {
    const rows = metricsByName(parsePrometheusText(TEXT)).get("poll_success_total") ?? [];
    render(<MetricTable name="poll_success_total" rows={rows} />);
    const table = screen.getByTestId("metrics-table-poll_success_total");
    expect(within(table).getByText('vtn="a"')).toBeVisible();
    expect(within(table).getByText("4")).toBeVisible();
    expect(screen.queryByTestId("metrics-raw-name-poll_success_total")).toBeNull();
  });

  it("MetricTable_shows_the_raw_name_under_a_human_label", () => {
    render(<MetricTable name="poll_success_total" label="Poll successes" rows={[]} />);
    expect(screen.getByText("Poll successes")).toBeVisible();
    expect(screen.getByTestId("metrics-raw-name-poll_success_total")).toHaveTextContent("poll_success_total");
  });
});

describe("MetricsHeading", () => {
  it("MetricsHeading_shows_a_dash_before_the_first_fetch", () => {
    render(<MetricsHeading dataUpdatedAt={0} />);
    expect(screen.getByTestId("metrics-last-updated")).toHaveTextContent("Last updated: —");
  });
});
