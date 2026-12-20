/** The Dashboards' count tiles (lab-ui CountCard, R-155): count, optional name preview, ids from the title. */
import { render, screen, within } from "@testing-library/react";
import { describe, it, expect } from "vitest";
import { CountCard } from "@lab/ui/CountCard";

const vens = [
  { id: "v1", venName: "ven-1" },
  { id: "v2", venName: null },
  { id: "v3", venName: "ven-3" },
  { id: "v4", venName: "ven-4" },
];

describe("CountCard", () => {
  it("CountCard_counts_the_items_under_ids_derived_from_the_title", () => {
    render(<CountCard title="VENs" items={vens} />);
    expect(screen.getByTestId("dash-vens-card")).toHaveTextContent("VENs");
    expect(screen.getByTestId("dash-vens-count")).toHaveTextContent("4");
    expect(screen.queryByText("ven-1")).toBeNull();
  });

  it("CountCard_lists_the_first_three_names_when_given_a_name", () => {
    render(<CountCard title="VENs" items={vens} nameOf={(v) => v.venName ?? v.id} />);
    const card = screen.getByTestId("dash-vens-card");
    expect(within(card).getByText("ven-1")).toBeVisible();
    expect(within(card).getByText("v2")).toBeVisible();
    expect(within(card).getByText("ven-3")).toBeVisible();
    expect(within(card).queryByText("ven-4")).toBeNull();
  });

  it("CountCard_counts_zero_while_loading", () => {
    render(<CountCard title="Events" items={undefined} />);
    expect(screen.getByTestId("dash-events-count")).toHaveTextContent("0");
  });
});
