import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { bandFor, errorHalfWidth } from "../utils/planAccuracy";
import { PlanAccuracyNote } from "../components/PlanAccuracyNote";
import type { BandAccuracy, GapRow, PlanAccuracy } from "../api/types";

const band = (fromHours: number, toHours: number, mae: number | null, enough = true): BandAccuracy => ({
  fromHours,
  toHours,
  label: `${fromHours}–${toHours} h`,
  meanAbsErrorKw: enough ? mae : null,
  biasKw: enough ? -0.5 : null,
  hours: enough ? 160 : 10,
  enough,
});
const ACCURACY: PlanAccuracy = {
  windowFrom: "2026-12-14T19:00:00Z",
  windowTo: "2026-12-21T18:00:00Z",
  vens: 19,
  bands: [band(0, 1, 1.9), band(1, 6, 2.8), band(6, 24, 3.4), band(24, 48, 4.3)],
};
const NOW = Date.parse("2026-12-24T09:00:00Z");
const row = (h: number): GapRow => ({
  start: new Date(NOW + h * 3_600_000).toISOString(),
  end: new Date(NOW + (h + 1) * 3_600_000).toISOString(),
  targetKw: 0,
  plannedKw: 10,
  gapKw: 10,
  contributingVens: 19,
  complete: true,
});

describe("plan accuracy", () => {
  it("bandFor_finds_the_band_a_lead_falls_in_and_the_last_beyond_it", () => {
    expect(bandFor(ACCURACY, 0.5)?.fromHours).toBe(0);
    expect(bandFor(ACCURACY, 3)?.fromHours).toBe(1);
    expect(bandFor(ACCURACY, 30)?.fromHours).toBe(24);
    expect(bandFor(ACCURACY, 70)?.fromHours).toBe(24);
    expect(bandFor(ACCURACY, -1)?.fromHours).toBe(0);
  });

  it("errorHalfWidth_widens_further_ahead", () => {
    const half = errorHalfWidth(ACCURACY, NOW);
    expect(half(row(0))).toBe(1.9);
    expect(half(row(2))).toBe(2.8);
    expect(half(row(30))).toBe(4.3);
  });

  it("errorHalfWidth_draws_no_band_where_history_is_short", () => {
    const thin = { ...ACCURACY, bands: [band(0, 1, null, false), ...ACCURACY.bands.slice(1)] };
    expect(errorHalfWidth(thin, NOW)(row(0))).toBeNull();
  });

  it("the note names the window, the VENs and every band, and says when there is too little", () => {
    render(<PlanAccuracyNote accuracy={{ ...ACCURACY, bands: [...ACCURACY.bands.slice(0, 3), band(24, 48, null, false)] }} />);
    expect(screen.getByTestId("plan-accuracy-window")).toHaveTextContent("19 VENs");
    expect(screen.getByTestId("plan-accuracy-1")).toHaveTextContent("2.8 kW");
    expect(screen.getByTestId("plan-accuracy-24")).toHaveTextContent("not enough history");
  });

  it("the note says there is no figure at all when no band has enough history", () => {
    render(<PlanAccuracyNote accuracy={{ ...ACCURACY, bands: ACCURACY.bands.map((b) => band(b.fromHours, b.toHours, null, false)) }} />);
    expect(screen.getByTestId("plan-accuracy-none")).toHaveTextContent("Not enough history");
  });
});
