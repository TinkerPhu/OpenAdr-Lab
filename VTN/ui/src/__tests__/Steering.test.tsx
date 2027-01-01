import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { MemoryRouter } from "react-router-dom";
import { SteeringPage } from "../pages/Steering";

const vens = ["ven-4", "ven-5", "ven-6"].map((venName) => ({
  venName,
  netPowerKw: 1,
  state: "online",
  receivedAt: "2026-12-24T09:00:00Z",
}));
vi.mock("../api/hooks", () => ({
  useFleetPower: () => ({ data: { vens, fleet: {} }, isError: false }),
  usePlannedSignals: () => ({ data: undefined }),
  useVens: () => ({
    data: [
      { id: "a", venName: "ven-4", targets: ["ven-4", "feeder-east"], createdDateTime: null },
      { id: "b", venName: "ven-5", targets: ["ven-5"], createdDateTime: null },
      { id: "c", venName: "ven-6", targets: ["ven-6", "feeder-east"], createdDateTime: null },
    ],
  }),
  useFleetSignals: (back: number, ahead: number) => {
    seen.signalsQuery.push([back, ahead]);
    return { data: undefined };
  },
}));
const seen: Record<string, unknown[]> = {
  objective: [],
  workbench: [],
  signalsQuery: [],
  effect: [],
};
const last = (k: string) => seen[k][seen[k].length - 1];
vi.mock("../components/ObjectiveControl", () => ({
  ObjectiveControl: (p: { selected: string[] }) => {
    seen.objective.push(p.selected);
    return <div data-testid="objective-stub" />;
  },
}));
type Slices = ReadonlySet<number>;
type EditorProps = {
  kind: { id: string };
  idPrefix: string;
  window?: unknown;
  audience?: { targets: string[] };
  draft: { eventName: string } | null;
  onDraft: (d: unknown) => void;
  publishedId?: number;
  selection: Slices;
  onSelect: (slices: number[], mode: "replace" | "add" | "toggle") => void;
};
vi.mock("../components/SignalEditor", () => ({
  SignalEditor: (p: EditorProps) => {
    seen.workbench.push([p.kind.id, p.idPrefix, p.window, p.audience?.targets]);
    return (
      <div
        data-testid={`${p.idPrefix}-stub`}
        data-draft={p.draft?.eventName ?? ""}
        data-published-id={p.publishedId ?? ""}
        data-selected={[...p.selection].join(",")}
      >
        <button data-testid={`${p.idPrefix}-select-stub`} onClick={() => p.onSelect([40, 41], "replace")} />
        <button data-testid={`${p.idPrefix}-edit-stub`} onClick={() => p.onDraft({ ...p.draft, eventName: "edited" })} />
      </div>
    );
  },
}));
vi.mock("../components/SignalEffectCard", () => ({
  SignalEffectPicker: (p: { selection: Slices; vens: string[] }) => {
    seen.effect.push([[...p.selection], p.vens]);
    return <div data-testid="effect-picker-stub" />;
  },
}));
vi.mock("../components/PublishedTiles", () => ({
  PublishedTiles: (p: { kind: { id: string }; onLoad: (d: unknown, id: number) => void; selectedId?: number }) => (
    <button
      data-testid="published-stub"
      data-kind={p.kind.id}
      data-selected-id={p.selectedId ?? ""}
      onClick={() =>
        p.onLoad({
          eventName: "evening cap",
          programID: "p",
          types: ["IMPORT_CAPACITY_LIMIT"],
          intervals: [{ start: "2026-12-24T09:00:00Z", end: "2026-12-24T10:00:00Z", values: {} }],
          recurrence: { kind: "forever" },
          targets: [],
          priority: null,
        }, 7)
      }
    />
  ),
}));
/** The page as the app mounts it, under the router that holds its `?scope=`. */
function renderSteering(url = "/steering") {
  return render(
    <MemoryRouter initialEntries={[url]}>
      <SteeringPage />
    </MemoryRouter>,
  );
}
const kindAndId = () => seen.workbench.map((w) => (w as unknown[]).slice(0, 2));

describe("SteeringPage", () => {
  it("hands the ticked VENs to the objective control and the workbenches", () => {
    renderSteering();
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("Whole fleet: all 3 VENs");
    fireEvent.click(screen.getByTestId("ven-picker-single"));
    fireEvent.click(screen.getByTestId("ven-pick-ven-5"));
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("1 of 3 VENs");
    expect(last("objective")).toEqual(["ven-5"]);
    expect(last("workbench")).toEqual(["limit", "steer-limit", expect.anything(), ["ven-5"]]);
    fireEvent.click(screen.getByTestId("ven-picker-fleet"));
    expect(last("workbench")).toEqual(["limit", "steer-limit", expect.anything(), []]);
  });

  it("steers a tag: its VENs to the objective, the tag itself to the workbenches", () => {
    renderSteering();
    fireEvent.click(screen.getByTestId("ven-picker-tag-feeder-east"));
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("Tag feeder-east: 2 VENs");
    expect(last("objective")).toEqual(["ven-4", "ven-6"]);
    expect(last("workbench")).toEqual(["limit", "steer-limit", expect.anything(), ["feeder-east"]]);
  });

  it("opens on the scope the URL names, so a reload keeps it", () => {
    renderSteering("/steering?scope=tag:feeder-east");
    expect(screen.getByTestId("ven-picker-summary")).toHaveTextContent("Tag feeder-east: 2 VENs");
  });

  it("puts a tariff and a limits workbench on the page, told apart by their ids", () => {
    renderSteering();
    expect(kindAndId()).toContainEqual(["tariff", "steer-tariff"]);
    expect(kindAndId()).toContainEqual(["limit", "steer-limit"]);
  });

  it("reads the signals of the next 48 h and gives the editors that window", () => {
    seen.workbench.length = 0;
    renderSteering();
    expect(seen.signalsQuery).toContainEqual([0, 48 * 60]);
    expect(seen.workbench.length).toBeGreaterThan(0);
    for (const w of seen.workbench) {
      expect((w as unknown[])[2]).toEqual({ backMinutes: 0, aheadMinutes: 48 * 60, tickMinutes: 360 });
    }
  });

  // UC 16: four cards; the tabs switch only the editor card, the plan card stays.
  it("SteeringPage_shows_its_cards_in_order_and_the_tabs_switch_only_the_editor", () => {
    renderSteering("/steering?lever=tariff");
    const order = ["steering-vens-card", "published-stub", "steering-act-card", "steering-effect-card"].map((id) =>
      screen.getByTestId(id),
    );
    for (let i = 1; i < order.length; i++) {
      expect(order[i - 1].compareDocumentPosition(order[i]) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    }
    expect(screen.getByTestId("steer-tariff-stub")).toBeVisible();
    expect(screen.getByTestId("steer-limit-stub")).not.toBeVisible();
    fireEvent.click(screen.getByTestId("steering-lever-limits"));
    expect(screen.getByTestId("steer-limit-stub")).toBeVisible();
    expect(screen.getByTestId("steer-tariff-stub")).not.toBeVisible();
    expect(screen.getByTestId("effect-picker-stub")).toBeInTheDocument();
  });

  it("SteeringPage_shares_one_selection_between_the_editors_and_the_plan_card", () => {
    seen.effect.length = 0;
    renderSteering();
    fireEvent.click(screen.getByTestId("steer-tariff-select-stub"));
    expect(screen.getByTestId("steer-tariff-stub")).toHaveAttribute("data-selected", "40,41");
    expect(screen.getByTestId("steer-limit-stub")).toHaveAttribute("data-selected", "40,41");
    expect(seen.effect[seen.effect.length - 1]).toEqual([[40, 41], []]);
  });

  it("SteeringPage_shows_the_published_patterns_of_the_open_tab_and_loads_one_into_its_editor", () => {
    renderSteering("/steering?lever=tariff");
    expect(screen.getByTestId("published-stub")).toHaveAttribute("data-kind", "tariff");
    fireEvent.click(screen.getByTestId("steering-lever-limits"));
    expect(screen.getByTestId("published-stub")).toHaveAttribute("data-kind", "limit");
    fireEvent.click(screen.getByTestId("published-stub"));
    expect(screen.getByTestId("steer-limit-stub")).toHaveAttribute("data-draft", "evening cap");
  });

  it("SteeringPage_lets_a_save_of_a_loaded_tile_name_it_until_the_draft_is_edited", () => {
    renderSteering("/steering?lever=limits");
    fireEvent.click(screen.getByTestId("published-stub"));
    expect(screen.getByTestId("steer-limit-stub")).toHaveAttribute("data-published-id", "7");
    expect(screen.getByTestId("steer-tariff-stub")).toHaveAttribute("data-published-id", "");
    fireEvent.click(screen.getByTestId("steer-limit-edit-stub"));
    expect(screen.getByTestId("steer-limit-stub")).toHaveAttribute("data-published-id", "");
    expect(screen.getByTestId("published-stub")).toHaveAttribute("data-selected-id", "7");
    fireEvent.click(screen.getByTestId("steering-lever-tariff"));
    expect(screen.getByTestId("published-stub")).toHaveAttribute("data-selected-id", "");
  });
});
