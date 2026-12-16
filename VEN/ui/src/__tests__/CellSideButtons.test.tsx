import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, it, expect, vi } from "vitest";
import { CellSideButtons } from "../components/controller/CellSideButtons";

describe("CellSideButtons", () => {
  it("names both buttons after the cell and reports each click", async () => {
    const onTogglePin = vi.fn();
    const onToggleTall = vi.fn();
    const user = userEvent.setup();
    render(
      <CellSideButtons
        testIdPrefix="grid-rates-cell"
        pinned={false}
        onTogglePin={onTogglePin}
        tall={false}
        onToggleTall={onToggleTall}
      />
    );

    await user.click(screen.getByTestId("grid-rates-cell-pin-btn"));
    await user.click(screen.getByTestId("grid-rates-cell-tall-expand-btn"));

    expect(onTogglePin).toHaveBeenCalledTimes(1);
    expect(onToggleTall).toHaveBeenCalledTimes(1);
  });

  it("labels each button by the state it would leave", () => {
    const { rerender } = render(
      <CellSideButtons testIdPrefix="c" pinned={false} onTogglePin={() => {}} tall={false} onToggleTall={() => {}} />
    );
    expect(screen.getByLabelText("Pin to top")).toBeInTheDocument();
    expect(screen.getByLabelText("Expand chart")).toBeInTheDocument();

    rerender(<CellSideButtons testIdPrefix="c" pinned tall onTogglePin={() => {}} onToggleTall={() => {}} />);
    expect(screen.getByLabelText("Unpin")).toBeInTheDocument();
    expect(screen.getByLabelText("Collapse chart")).toBeInTheDocument();
  });
});
