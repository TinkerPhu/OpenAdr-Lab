import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { VtnEvent } from "../api/types";

const ev = (id: string, created: string | null, name = id): VtnEvent => ({
  id,
  programID: "p",
  eventName: name,
  createdDateTime: created,
  targets: ["ven-1"],
});
const events = [ev("old", "2026-12-01T10:00:00Z"), ev("new", "2026-12-29T10:00:00Z"), ev("undated", null)];
vi.mock("../api/hooks", () => ({ useEvents: () => ({ data: events }) }));
const shown: unknown[] = [];
vi.mock("../components/PlanComparison", () => ({
  PlanComparison: (p: { changedAt: string; eventId: string; window?: unknown; tickMinutes?: number }) => {
    shown.push(["comparison", p.eventId, p.changedAt]);
    shown.push(["comparison-window", p.window, p.tickMinutes]);
    return null;
  },
}));
vi.mock("../components/SignalEffectTable", () => ({
  SignalEffectTable: (p: { eventId: string; since: string; window?: unknown }) => {
    shown.push(["effect", p.eventId, p.since]);
    shown.push(["effect-window", p.window]);
    return null;
  },
}));

import { eventsNewestFirst, SignalEffectPicker } from "../components/SignalEffectCard";

describe("SignalEffectPicker", () => {
  it("eventsNewestFirst_keeps_dated_events_newest_first", () => {
    expect(eventsNewestFirst(events).map((e) => e.id)).toEqual(["new", "old"]);
  });

  it("SignalEffectPicker_shows_the_effect_of_the_chosen_earlier_event_since_its_creation", () => {
    render(<SignalEffectPicker nowMs={Date.parse("2026-12-30T09:00:00Z")} />);
    // Opens on the newest event of the last day.
    expect(screen.getByTestId("signal-effect-card")).toHaveTextContent("before and after “new”");
    fireEvent.change(screen.getByTestId("signal-effect-event-select"), { target: { value: "old" } });
    expect(screen.getByTestId("signal-effect-card")).toHaveTextContent("before and after “old”");
    expect(shown).toContainEqual(["comparison", "old", "2026-12-01T10:00:00Z"]);
    expect(shown).toContainEqual(["effect", "old", "2026-12-01T10:00:00Z"]);
  });

  it("SignalEffectPicker_draws_the_page_window_with_its_ticks_where_the_page_gives_one", () => {
    shown.length = 0;
    const nowMs = Date.parse("2026-12-30T09:00:00Z");
    render(<SignalEffectPicker nowMs={nowMs} window={{ backMinutes: 0, aheadMinutes: 2880, tickMinutes: 360 }} />);
    const span = { tMin: nowMs, tMax: nowMs + 2880 * 60_000 };
    expect(shown).toContainEqual(["comparison-window", span, 360]);
    expect(shown).toContainEqual(["effect-window", span]);
  });

  it("SignalEffectPicker_opens_on_nothing_when_the_newest_event_is_older_than_a_day", () => {
    render(<SignalEffectPicker nowMs={Date.parse("2027-01-05T09:00:00Z")} />);
    expect(screen.queryByTestId("signal-effect-card")).toBeNull();
  });
});
