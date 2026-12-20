/** The list pages' search box (lab-ui SearchField): test id and accessible name come from one noun. */
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, it, expect, vi } from "vitest";
import { SearchField } from "@lab/ui/SearchField";

describe("SearchField", () => {
  it("SearchField_derives_test_id_and_accessible_name_from_the_noun", () => {
    render(<SearchField value="" onChange={() => {}} noun="VENs" />);
    expect(screen.getByTestId("vens-search")).toBe(screen.getByRole("textbox", { name: "Search VENs" }));
  });

  it("SearchField_reports_each_edit_as_the_new_query", async () => {
    const onChange = vi.fn();
    render(<SearchField value="" onChange={onChange} noun="events" />);
    await userEvent.type(screen.getByTestId("events-search"), "x");
    expect(onChange).toHaveBeenCalledWith("x");
  });
});
