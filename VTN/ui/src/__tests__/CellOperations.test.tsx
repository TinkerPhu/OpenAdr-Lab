import { describe, it, expect, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { CellOperations } from "../components/CellOperations";
import { dayPattern } from "../utils/dayPattern";
import { buildSignalRegistry } from "../utils/signalRegistry";
import type { SignalDraft } from "../utils/signalDraft";

const REGISTRY = buildSignalRegistry([
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "EXPORT_PRICE", units: "KWH", currency: "EUR" },
]);
const MIDNIGHT = Date.parse("2026-10-18T00:00:00Z");
const tariff = () => dayPattern(["PRICE", "EXPORT_PRICE"], MIDNIGHT, 60, (t) => (t === "PRICE" ? 0.2 : 0.05));

function setup(rows: number[]) {
  const onChange = vi.fn<(d: SignalDraft) => void>();
  render(<CellOperations draft={tariff()} entries={REGISTRY} rows={rows} onChange={onChange} idPrefix="t" />);
  return onChange;
}

describe("CellOperations", () => {
  it("CellOperations_adds_the_operand_to_the_selected_columns_of_the_chosen_signal", () => {
    const onChange = setup([1, 2]);
    expect(screen.getByTestId("t-ops-count")).toHaveTextContent("2 columns selected");
    fireEvent.change(screen.getByTestId("t-ops-op"), { target: { value: "add" } });
    fireEvent.change(screen.getByTestId("t-ops-operand"), { target: { value: "0.05" } });
    fireEvent.click(screen.getByTestId("t-ops-apply"));
    const d = onChange.mock.calls[0][0];
    expect(d.intervals.slice(0, 3).map((r) => r.values.PRICE)).toEqual([0.2, 0.25, 0.25]);
    expect(d.intervals[1].values.EXPORT_PRICE).toBe(0.05);
  });

  it("CellOperations_can_gain_every_signal_at_once", () => {
    const onChange = setup([0]);
    fireEvent.change(screen.getByTestId("t-ops-signal"), { target: { value: "*" } });
    fireEvent.change(screen.getByTestId("t-ops-op"), { target: { value: "gain" } });
    fireEvent.change(screen.getByTestId("t-ops-operand"), { target: { value: "2" } });
    fireEvent.click(screen.getByTestId("t-ops-apply"));
    expect(onChange.mock.calls[0][0].intervals[0].values).toEqual({ PRICE: 0.4, EXPORT_PRICE: 0.1 });
  });

  it("CellOperations_is_disabled_without_a_selection_or_a_number", () => {
    setup([]);
    expect(screen.getByTestId("t-ops-apply")).toBeDisabled();
    expect(screen.getByTestId("t-ops-count")).toHaveTextContent("Select columns");
  });

  it("CellOperations_refuses_an_operand_that_is_not_a_number", () => {
    setup([0]);
    fireEvent.change(screen.getByTestId("t-ops-operand"), { target: { value: "abc" } });
    expect(screen.getByTestId("t-ops-apply")).toBeDisabled();
  });
});
