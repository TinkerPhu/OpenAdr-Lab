import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PlanAccuracyNote } from "../components/PlanAccuracyNote";
import type { BandAccuracy, PlanAccuracy } from "../api/types";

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
describe("plan accuracy", () => {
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
