import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SignalEffectTable, venEffectPlans } from "../components/SignalEffectTable";
import type { SignalEffect } from "../api/types";

let answer: { data?: SignalEffect; isError?: boolean } = {};
const asked: unknown[] = [];
const charted: unknown[] = [];
vi.mock("../components/FleetPlanChart", () => ({
  FleetPlanChart: (p: unknown) => {
    charted.push(p);
    return <div data-testid="plan-chart-stub" />;
  },
}));
vi.mock("../api/hooks", () => ({
  useSignalEffect: (eventId: string, since: string) => {
    asked.push([eventId, since]);
    return answer;
  },
}));

const hour = { start: "2026-12-28T18:00:00Z", end: "2026-12-28T19:00:00Z", beforeKw: 8, afterKw: 1 };
const effect = (over: Partial<SignalEffect> = {}): SignalEffect => ({
  since: "2026-12-28T14:00:00Z",
  vens: [
    {
      ven: "ven-1",
      beforePlanId: "p1",
      afterPlanId: "p2",
      replanned: true,
      hours: [hour],
      assets: [{ asset: "ev", addedKwh: 7, removedKwh: 7 }],
      netChangeKwh: 0,
      extraCostEur: -0.35,
    },
    {
      ven: "ven-2",
      beforePlanId: null,
      afterPlanId: "q2",
      replanned: true,
      hours: [],
      assets: [],
      netChangeKwh: 0,
      extraCostEur: null,
    },
  ],
  fleet: [],
  freedom: { envelopeCutKwh: null, venHoursTouched: 4, extraCostEur: -0.35 },
  ...over,
});

describe("SignalEffectTable", () => {
  it("SignalEffectTable_shows_what_each_asset_moved_and_the_freedom_a_tariff_took", () => {
    answer = { data: effect() };
    render(<SignalEffectTable eventId="ev-1" since="2026-12-28T14:00:00Z" nowMs={0} />);
    expect(asked).toContainEqual(["ev-1", "2026-12-28T14:00:00Z"]);
    expect(screen.getByTestId("signal-effect-ven-1-assets")).toHaveTextContent("ev +7.0 / −7.0 kWh");
    // The row reads left to right: the VEN, its change per hour (8 kW before, 1 after), then totals.
    expect(screen.getByTestId("signal-effect-ven-1")).toHaveTextContent(/^ven-1−7\.0yes\+0\.0−0\.35ev/);
    expect(screen.getByTestId("signal-effect-ven-2")).toHaveTextContent("no plan before");
    const freedom = screen.getByTestId("signal-effect-freedom");
    expect(freedom).toHaveTextContent("4 VEN-hours touched");
    expect(freedom).not.toHaveTextContent("envelope");
  });

  it("SignalEffectTable_shows_only_the_hours_of_the_page_window_and_draws_that_window", () => {
    answer = { data: effect() };
    charted.length = 0;
    const window = { tMin: Date.parse("2026-12-28T19:00:00Z"), tMax: Date.parse("2026-12-30T19:00:00Z") };
    render(<SignalEffectTable eventId="ev-1" since="2026-12-28T14:00:00Z" nowMs={0} window={window} tickMinutes={360} />);
    // The only compared hour (18:00-19:00Z) ended at the window's start: no column for it.
    expect(screen.getByTestId("signal-effect-ven-1")).toHaveTextContent(/^ven-1yes/);
    expect(charted[charted.length - 1]).toMatchObject({ window, tickMinutes: 360 });
  });

  it("SignalEffectTable_names_the_envelope_a_limit_cuts", () => {
    answer = { data: effect({ freedom: { envelopeCutKwh: 8, venHoursTouched: 2, extraCostEur: null } }) };
    render(<SignalEffectTable eventId="ev-2" since="2026-12-28T14:00:00Z" nowMs={0} />);
    expect(screen.getByTestId("signal-effect-freedom")).toHaveTextContent(
      "envelope cut 8.0 kWh · 2 VEN-hours touched · extra cost unknown",
    );
  });

  it("SignalEffectTable_says_so_when_the_effect_cannot_be_read", () => {
    answer = { isError: true };
    render(<SignalEffectTable eventId="ev-3" since="2026-12-28T14:00:00Z" nowMs={0} />);
    expect(screen.getByTestId("signal-effect-unavailable")).toBeInTheDocument();
  });

  it("SignalEffectTable_draws_the_first_VEN_with_hours_and_another_on_click", () => {
    const withHours = effect();
    withHours.vens[1] = { ...withHours.vens[1], hours: [{ ...hour, beforeKw: -2, afterKw: 3 }] };
    answer = { data: withHours };
    charted.length = 0;
    render(<SignalEffectTable eventId="ev-4" since="2026-12-28T14:00:00Z" nowMs={0} />);
    expect(screen.getByTestId("signal-effect-ven-chart-title")).toHaveTextContent("ven-1:");
    fireEvent.click(screen.getByTestId("signal-effect-ven-2"));
    expect(screen.getByTestId("signal-effect-ven-chart-title")).toHaveTextContent("ven-2:");
  });

  it("SignalEffectTable_says_when_no_VEN_has_hours_yet", () => {
    const none = effect();
    none.vens = none.vens.map((v) => ({ ...v, hours: [] }));
    answer = { data: none };
    render(<SignalEffectTable eventId="ev-5" since="2026-12-28T14:00:00Z" nowMs={0} />);
    expect(screen.getByTestId("signal-effect-no-hours")).toBeInTheDocument();
    expect(screen.queryByTestId("signal-effect-ven-chart")).toBeNull();
  });
});

describe("venEffectPlans", () => {
  it("venEffectPlans_splits_each_hour_into_import_and_export_after_and_before", () => {
    const { after, before } = venEffectPlans({ ...effect().vens[0], hours: [{ ...hour, beforeKw: -2, afterKw: 3 }] });
    expect(after.points).toEqual([{ ts: hour.start, netImportKw: 3, netExportKw: 0, contributingVens: 1 }]);
    expect(before.points).toEqual([{ ts: hour.start, netImportKw: 0, netExportKw: 2, contributingVens: 1 }]);
  });
});
