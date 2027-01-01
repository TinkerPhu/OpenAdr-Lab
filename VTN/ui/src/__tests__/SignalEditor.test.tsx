import { fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import type { FleetSignals, SignalBand, SteeringPublish } from "../api/types";
import { SignalEditor } from "../components/SignalEditor";
import { COCKPIT_WINDOW } from "../components/fleetChartWindow";
import { buildSignalRegistry } from "../utils/signalRegistry";
import type { SignalDraft } from "../utils/signalDraft";
import { TARIFF_KIND } from "../utils/signalKinds";
import { NO_SLICES } from "../utils/dayPattern";

const NOW = Date.parse("2026-12-31T12:20:00Z");
const REGISTRY = buildSignalRegistry([
  { payloadType: "PRICE", units: "KWH", currency: "EUR" },
  { payloadType: "EXPORT_PRICE", units: "KWH", currency: "EUR" },
]);
const sent: SteeringPublish[] = [];
let programs: { id: string }[] = [{ id: "prog-1" }];
vi.mock("../api/hooks", () => ({
  useSignalRegistry: () => ({ data: REGISTRY }),
  usePrograms: () => ({ data: programs }),
  useEvents: () => ({ data: [] }),
  useSignalPreview: () => ({ data: { bands: [], repeatsUntil: "2027-03-10T12:00:00Z" } }),
  useSteeringReplaced: () => ({ data: [{ eventID: "ev-old", eventName: "old tariff", vens: ["ven-1", "ven-2"] }] }),
  useSteeringPublish: () => ({ mutate: (body: SteeringPublish) => sent.push(body), isPending: false, isError: false }),
  useSteeringDrafts: () => ({ data: [] }),
  useSaveSteeringDraft: () => ({ mutate: vi.fn(), isPending: false, isError: false }),
  useDeleteSteeringDraft: () => ({ mutate: vi.fn() }),
}));
vi.mock("../components/FleetSignalChart", () => ({ FleetSignalChart: () => <div data-testid="chart-stub" /> }));

const band = (value: number, eventID: string): SignalBand => ({
  from: "2026-12-31T00:00:00Z",
  to: "2027-01-02T00:00:00Z",
  eventID,
  eventName: eventID,
  payloadType: "PRICE",
  value,
});
const signals = (vens: [string, number, string][]): FleetSignals => ({
  from: "2026-12-31T12:00:00Z",
  to: "2027-01-02T12:00:00Z",
  rejectedEvents: 0,
  vens: vens.map(([venName, v, ev]) => ({
    venName,
    bands: [band(v, ev), { ...band(0.05, ev), payloadType: "EXPORT_PRICE" }],
  })),
});

function Page({ fleet }: { fleet: FleetSignals }) {
  const [draft, setDraft] = useState<SignalDraft | null>(null);
  return (
    <SignalEditor
      kind={TARIFF_KIND}
      idPrefix="t"
      audience={{ targets: [], label: "Whole fleet" }}
      vens={[]}
      nowMs={NOW}
      window={COCKPIT_WINDOW}
      draft={draft}
      onDraft={setDraft}
      selection={NO_SLICES}
      onSelect={() => {}}
      signals={fleet}
    />
  );
}
const price = (i: number) => (screen.getByTestId(`t-cell-PRICE-${i}`) as HTMLInputElement).value;

describe("SignalEditor", () => {
  it("SignalEditor_opens_on_the_tariff_in_force_as_a_24_hour_pattern_from_now", () => {
    render(<Page fleet={signals([["ven-1", 0.3, "a"], ["ven-2", 0.3, "a"]])} />);
    expect(screen.getAllByTestId(/^t-cell-PRICE-/)).toHaveLength(24);
    expect(price(0)).toBe("0.3");
  });

  it("SignalEditor_asks_which_tariff_to_load_when_the_chosen_VENs_have_several", () => {
    render(<Page fleet={signals([["ven-1", 0.3, "a"], ["ven-2", 0.3, "a"], ["ven-3", 0.5, "b"]])} />);
    fireEvent.click(screen.getByTestId("t-load-current"));
    fireEvent.click(screen.getByTestId("t-load-ven-3"));
    expect(price(0)).toBe("0.5");
  });

  it("SignalEditor_switches_to_15_minute_intervals_keeping_the_values", () => {
    render(<Page fleet={signals([["ven-1", 0.3, "a"]])} />);
    fireEvent.click(screen.getByTestId("t-interval-15"));
    expect(screen.getAllByTestId(/^t-cell-PRICE-/)).toHaveLength(96);
    expect(price(95)).toBe("0.3");
  });

  it("SignalEditor_publishes_a_pattern_that_replaces_what_is_in_force_and_says_how_far_receivers_read", () => {
    sent.length = 0;
    render(<Page fleet={signals([["ven-1", 0.3, "a"]])} />);
    fireEvent.click(screen.getByTestId("t-publish-btn"));
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByTestId("publish-replaced")).toHaveTextContent("Removes: old tariff (2 VENs)");
    expect(within(dialog).getByTestId("publish-repeats-until")).toHaveTextContent("2000 intervals ahead of its now");
    fireEvent.click(within(dialog).getByTestId("t-publish-confirm"));
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({ kind: "tariff", payloadTypes: ["PRICE", "EXPORT_PRICE"], vens: [], audience: "Whole fleet" });
    // From the interval holding now, repeating without an end.
    const event = sent[0].event as { intervalPeriod: { start: string }; duration?: string };
    expect(event.intervalPeriod.start).toBe("2026-12-31T12:00:00.000Z");
  });

  it("SignalEditor_publishes_to_the_program_that_loaded_after_the_draft_was_built", () => {
    sent.length = 0;
    programs = [];
    const fleet = signals([["ven-1", 0.3, "a"]]);
    const { rerender } = render(<Page fleet={fleet} />);
    programs = [{ id: "prog-1" }];
    rerender(<Page fleet={fleet} />);
    fireEvent.click(screen.getByTestId("t-publish-btn"));
    fireEvent.click(within(screen.getByRole("dialog")).getByTestId("t-publish-confirm"));
    expect((sent[0].event as { programID: string }).programID).toBe("prog-1");
  });

  it("SignalEditor_disables_Publish_and_says_why_when_a_cell_is_empty", () => {
    render(<Page fleet={signals([["ven-1", 0.3, "a"]])} />);
    fireEvent.change(screen.getByTestId("t-cell-PRICE-3"), { target: { value: "" } });
    fireEvent.blur(screen.getByTestId("t-cell-PRICE-3"));
    expect(screen.getByTestId("t-publish-btn")).toBeDisabled();
    expect(screen.getByTestId("t-publish-block")).toHaveTextContent("1 empty cell");
  });
});
