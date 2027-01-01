import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { FleetSignals, PublishedPattern } from "../api/types";
import { eventsInForce, PublishedTiles, sparkPoints } from "../components/PublishedTiles";
import { publishBlock } from "../components/SignalEditor";
import { dayPattern } from "../utils/dayPattern";
import { LIMIT_KIND, TARIFF_KIND } from "../utils/signalKinds";

const NOW = Date.parse("2026-12-31T12:00:00Z");
const draft = dayPattern(["PRICE", "EXPORT_PRICE"], NOW, 60, (type, at) =>
  type === "PRICE" ? 0.2 + (new Date(at).getUTCHours() % 3) * 0.1 : 0.05,
);
const published = (id: number, eventID: string, kind: string, at: string): PublishedPattern => ({
  id,
  kind,
  eventID,
  eventName: `${kind} ${id}`,
  audience: "Whole fleet",
  vens: [],
  publishedAt: at,
  draft,
});
const lists: Record<string, PublishedPattern[]> = {
  tariff: [
    { ...published(1, "ev-old", "tariff", "2026-12-31T08:00:00Z"), savedName: "balance 01", lowestPeakImportKw: 38.04 },
    published(2, "ev-live", "tariff", "2026-12-31T11:00:00Z"),
  ],
  limit: [published(3, "ev-cap", "limit", "2026-12-31T10:00:00Z")],
};
vi.mock("../api/hooks", () => ({
  useSteeringPublished: (kind: string) => ({ data: lists[kind] }),
}));

const live: FleetSignals = {
  from: "2026-12-31T00:00:00Z",
  to: "2027-01-02T00:00:00Z",
  rejectedEvents: 0,
  vens: [
    {
      venName: "ven-1",
      bands: [
        { from: "2026-12-31T11:00:00Z", to: "2026-12-31T13:00:00Z", eventID: "ev-live", eventName: null, payloadType: "PRICE", value: 0.3 },
        { from: "2026-12-31T08:00:00Z", to: "2026-12-31T09:00:00Z", eventID: "ev-old", eventName: null, payloadType: "PRICE", value: 0.3 },
      ],
    },
  ],
};

describe("PublishedTiles", () => {
  it("PublishedTiles_shows_the_open_kind_newest_first_with_the_one_in_force_marked", () => {
    render(<PublishedTiles kind={TARIFF_KIND} signals={live} nowMs={NOW} onLoad={() => {}} />);
    const tiles = screen.getAllByTestId(/^published-tile-/);
    expect(tiles.map((t) => t.dataset.testid)).toEqual(["published-tile-ev-live", "published-tile-ev-old"]);
    expect(tiles.map((t) => t.dataset.live)).toEqual(["true", "false"]);
  });

  it("PublishedTiles_loads_a_tile_on_a_double_click_only_and_draws_the_selected_one", () => {
    const onLoad = vi.fn();
    const { rerender } = render(<PublishedTiles kind={LIMIT_KIND} signals={live} nowMs={NOW} onLoad={onLoad} />);
    fireEvent.click(screen.getByTestId("published-tile-ev-cap"));
    expect(onLoad).not.toHaveBeenCalled();
    fireEvent.doubleClick(screen.getByTestId("published-tile-ev-cap"));
    expect(onLoad).toHaveBeenCalledWith(draft, 3);
    expect(screen.getByTestId("published-tile-ev-cap")).toHaveAttribute("data-selected", "false");
    rerender(<PublishedTiles kind={LIMIT_KIND} signals={live} nowMs={NOW} onLoad={onLoad} selectedId={3} />);
    expect(screen.getByTestId("published-tile-ev-cap")).toHaveAttribute("data-selected", "true");
  });

  it("PublishedTiles_names_a_tile_as_it_was_saved_and_shows_its_lowest_peak_second", () => {
    render(<PublishedTiles kind={TARIFF_KIND} signals={live} nowMs={NOW} onLoad={() => {}} />);
    expect(screen.getByTestId("published-name-ev-old")).toHaveTextContent("balance 01");
    expect(screen.getByTestId("published-peak-ev-old")).toHaveTextContent("Lowest peak 38.0 kW");
    expect(screen.getByTestId("published-name-ev-live")).toHaveTextContent("tariff 2");
    expect(screen.getByTestId("published-peak-ev-live")).toHaveTextContent("Lowest peak: not yet");
    const lines = screen.getByTestId("published-tile-ev-old").querySelectorAll(".MuiTypography-root");
    expect(lines[1]).toHaveTextContent("Lowest peak");
  });

  it("eventsInForce_lists_the_events_holding_now_only", () => {
    expect([...eventsInForce(live, NOW)]).toEqual(["ev-live"]);
  });

  it("sparkPoints_draws_the_first_signal_over_the_tile_width", () => {
    const pts = sparkPoints(draft).split(" ");
    expect(pts).toHaveLength(24);
    expect(pts[0].startsWith("0.0,")).toBe(true);
    expect(pts[23].startsWith("96.0,")).toBe(true);
  });
});

describe("publishBlock", () => {
  it("publishBlock_names_what_keeps_Publish_disabled", () => {
    expect(publishBlock([])).toBeNull();
    expect(
      publishBlock([
        { code: "value", message: "x", row: 1, type: "PRICE" },
        { code: "value", message: "x", row: 2, type: "PRICE" },
        { code: "range", message: "y", row: 3, type: "PRICE" },
      ] as never),
    ).toBe("2 empty cells, 1 value out of range");
  });
});
