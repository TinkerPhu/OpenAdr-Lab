import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SignalEffectTable } from "../components/SignalEffectTable";
import type { SignalEffect } from "../api/types";

let answer: { data?: SignalEffect; isError?: boolean } = {};
const asked: unknown[] = [];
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
    render(<SignalEffectTable eventId="ev-1" since="2026-12-28T14:00:00Z" />);
    expect(asked).toContainEqual(["ev-1", "2026-12-28T14:00:00Z"]);
    expect(screen.getByTestId("signal-effect-ven-1-assets")).toHaveTextContent("ev +7.0 / −7.0 kWh");
    expect(screen.getByTestId("signal-effect-ven-1")).toHaveTextContent("−0.35 EUR");
    expect(screen.getByTestId("signal-effect-ven-2")).toHaveTextContent("no plan before");
    const freedom = screen.getByTestId("signal-effect-freedom");
    expect(freedom).toHaveTextContent("4 VEN-hours touched");
    expect(freedom).not.toHaveTextContent("envelope");
  });

  it("SignalEffectTable_names_the_envelope_a_limit_cuts", () => {
    answer = { data: effect({ freedom: { envelopeCutKwh: 8, venHoursTouched: 2, extraCostEur: null } }) };
    render(<SignalEffectTable eventId="ev-2" since="2026-12-28T14:00:00Z" />);
    expect(screen.getByTestId("signal-effect-freedom")).toHaveTextContent(
      "envelope cut 8.0 kWh · 2 VEN-hours touched · extra cost unknown",
    );
  });

  it("SignalEffectTable_says_so_when_the_effect_cannot_be_read", () => {
    answer = { isError: true };
    render(<SignalEffectTable eventId="ev-3" since="2026-12-28T14:00:00Z" />);
    expect(screen.getByTestId("signal-effect-unavailable")).toBeInTheDocument();
  });
});
