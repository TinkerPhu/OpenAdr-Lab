import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { FleetVenLive, VtnEvent } from "../api/types";

const ev = (id: string, created: string | null, name = id): VtnEvent => ({
  id,
  programID: "p",
  eventName: name,
  createdDateTime: created,
  targets: ["ven-1"],
});
const events = [ev("old", "2026-12-01T10:00:00Z"), ev("new", "2026-12-29T10:00:00Z"), ev("undated", null)];
const switched = (venName: string, at: string): FleetVenLive => ({
  venName,
  netPowerKw: 0,
  state: "online",
  receivedAt: at,
  objective: {
    objective: "opportunistic",
    source: "fleet",
    set_at: at,
    profile_objective: "min_cost",
    available_objectives: ["min_cost", "opportunistic"],
  },
  objectiveChangedAt: at,
});
let vens: FleetVenLive[] = [];
vi.mock("../api/hooks", () => ({
  useEvents: () => ({ data: events }),
  useFleetPower: () => ({ data: { vens } }),
}));
const shown: unknown[] = [];
vi.mock("../components/PlanComparison", () => ({
  PlanComparison: (p: {
    changedAt: string;
    eventId?: string;
    targets: string[];
    what?: string;
    window?: unknown;
    tickMinutes?: number;
  }) => {
    shown.push(["comparison", p.eventId, p.changedAt]);
    shown.push(["comparison-targets", p.targets, p.what]);
    shown.push(["comparison-window", p.window, p.tickMinutes]);
    return null;
  },
}));
vi.mock("../components/SignalEffectTable", () => ({
  SignalEffectTable: (p: { change: { eventId?: string; since: string; vens: string[] }; window?: unknown }) => {
    shown.push(["effect", p.change.eventId, p.change.since]);
    shown.push(["effect-vens", p.change.vens]);
    shown.push(["effect-window", p.window]);
    return null;
  },
}));

import { SignalEffectPicker } from "../components/SignalEffectCard";
import { planChanges } from "../utils/planChange";

describe("SignalEffectPicker", () => {
  it("planChanges_lists_dated_events_and_the_newest_objective_switch_newest_first", () => {
    expect(planChanges(events, []).map((c) => c.key)).toEqual(["new", "old"]);
    const withSwitch = planChanges(events, [switched("ven-3", "2026-12-29T11:00:00Z"), switched("ven-2", "2026-12-29T11:01:00Z")]);
    expect(withSwitch.map((c) => c.key)).toEqual(["objective-switch", "new", "old"]);
    expect(withSwitch[0]).toMatchObject({
      name: "objective switch: opportunistic 2",
      since: "2026-12-29T11:00:00Z",
      vens: ["ven-2", "ven-3"],
    });
    expect(withSwitch[0].eventId).toBeUndefined();
  });

  it("SignalEffectPicker_opens_on_an_objective_switch_newer_than_the_newest_publish_as_on_a_publish", () => {
    shown.length = 0;
    vens = [switched("ven-2", "2026-12-29T11:00:00Z"), switched("ven-3", "2026-12-29T11:00:10Z")];
    render(<SignalEffectPicker nowMs={Date.parse("2026-12-30T09:00:00Z")} />);
    expect(screen.getByTestId("signal-effect-card")).toHaveTextContent("before “objective switch: opportunistic 2”");
    // "Before" is the plan just before the first VEN switched; the bar counts the switched VENs.
    expect(shown).toContainEqual(["comparison", undefined, "2026-12-29T11:00:00Z"]);
    expect(shown).toContainEqual(["comparison-targets", ["ven-2", "ven-3"], "the objective switch"]);
    expect(shown).toContainEqual(["effect", undefined, "2026-12-29T11:00:00Z"]);
    expect(shown).toContainEqual(["effect-vens", ["ven-2", "ven-3"]]);
    vens = [];
  });

  it("SignalEffectPicker_shows_the_effect_of_the_chosen_earlier_event_since_its_creation", () => {
    render(<SignalEffectPicker nowMs={Date.parse("2026-12-30T09:00:00Z")} />);
    // Opens on the newest event of the last day.
    expect(screen.getByTestId("signal-effect-card")).toHaveTextContent("before “new”");
    fireEvent.change(screen.getByTestId("signal-effect-event-select"), { target: { value: "old" } });
    expect(screen.getByTestId("signal-effect-card")).toHaveTextContent("before “old”");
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
