/**
 * Reading the BFF's plan accuracy (`plan_accuracy`) for one point of the plan: which lead-time
 * band it falls in, and the half-width of its error band. The bands and their figures are the
 * BFF's; this only finds the one a slot belongs to.
 */
import type { BandAccuracy, PlanAccuracy } from "../api/types";

const HOUR_MS = 3_600_000;

/** The band a plan point `leadHours` ahead of now falls in (beyond the last: the last). */
export function bandFor(accuracy: PlanAccuracy, leadHours: number): BandAccuracy | undefined {
  const lead = Math.max(0, leadHours);
  return (
    accuracy.bands.find((b) => lead >= b.fromHours && lead < b.toHours) ??
    accuracy.bands[accuracy.bands.length - 1]
  );
}

/** ± kW around the plan for one hour (a target slot or a plan hour), or null where its band has too little history. */
export function errorHalfWidth(accuracy: PlanAccuracy, nowMs: number) {
  return (row: { start: string }): number | null => {
    const band = bandFor(accuracy, (Date.parse(row.start) - nowMs) / HOUR_MS);
    return band?.enough ? band.meanAbsErrorKw : null;
  };
}
