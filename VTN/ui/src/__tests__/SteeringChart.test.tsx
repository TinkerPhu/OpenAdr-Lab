import { render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SteeringChart } from "../components/SteeringChart";
import type { GapRow, PlanHour } from "../api/types";

const props: Record<string, unknown>[] = [];
vi.mock("@lab/ui/TimeSeriesChart", () => ({
  TimeSeriesChart: (p: Record<string, unknown>) => {
    props.push(p);
    return null;
  },
}));
const row = (h: number, planned: number | null, target: number): GapRow => ({
  start: `2026-12-24T${h}:00:00.000Z`,
  end: `2026-12-24T${h + 1}:00:00.000Z`,
  targetKw: target,
  plannedKw: planned,
  gapKw: planned === null ? null : planned - target,
  contributingVens: 3,
  complete: true,
});

const hour = (h: number, planned: number | null): PlanHour => ({
  start: `2026-12-24T${h}:00:00.000Z`,
  end: `2026-12-24T${h + 1}:00:00.000Z`,
  plannedKw: planned,
  contributingVens: 3,
  complete: planned !== null,
});

describe("SteeringChart", () => {
  it("draws the plan hour by hour over the cockpit window before any target exists", () => {
    props.length = 0;
    const window = { tMin: Date.parse("2026-12-24T16:30:00Z"), tMax: Date.parse("2026-12-26T16:30:00Z") };
    render(<SteeringChart rows={[]} planHours={[hour(17, 50), hour(18, 52)]} window={window} nowMs={0} />);
    const data = props[0].data as { ts: number; values: Record<string, number | null> }[];
    expect(data.map((d) => d.values["Planned (net)"])).toEqual([50, 52, 52]);
    expect(data.map((d) => d.values.Target)).toEqual([null, null, null]);
    expect([props[0].tMin, props[0].tMax]).toEqual([window.tMin, window.tMax]);
  });

  it("SteeringChart_draws_the_fleet_import_limit_beside_the_plan_where_one_is_known", () => {
    props.length = 0;
    const at18 = Date.parse("2026-12-24T18:30:00.000Z");
    render(
      <SteeringChart
        rows={[]}
        planHours={[hour(17, 50), hour(18, 52)]}
        nowMs={0}
        fleetLimitAt={(ms) => (ms === at18 ? 45 : null)}
      />,
    );
    const data = props[0].data as { values: Record<string, number | null> }[];
    expect(data.map((d) => d.values["Fleet import limit (sum)"])).toEqual([null, 45, 45]);
    expect((props[0].series as { key: string }[]).map((s) => s.key)).toContain("Fleet import limit (sum)");
  });

  it("puts a target hour beside the plan hour that starts with it", () => {
    props.length = 0;
    render(<SteeringChart rows={[row(18, 52, 40)]} planHours={[hour(17, 50), hour(18, 52)]} nowMs={0} />);
    const data = props[0].data as { values: Record<string, number | null> }[];
    expect(data.map((d) => d.values["Planned (net)"])).toEqual([50, 52, 52]);
    expect(data.map((d) => d.values.Target)).toEqual([null, 40, 40]);
  });

  it("draws the BFF's planned and target values hour by hour, held to the last hour's end", () => {
    props.length = 0;
    render(<SteeringChart rows={[row(17, 50, 45), row(18, 52, 40)]} nowMs={0} />);
    const data = props[0].data as { ts: number; values: Record<string, number | null> }[];
    expect(data.map((d) => d.values["Planned (net)"])).toEqual([50, 52, 52]);
    expect(data.map((d) => d.values.Target)).toEqual([45, 40, 40]);
    expect(data[2].ts).toBe(Date.parse("2026-12-24T19:00:00.000Z"));
    expect(props[0].bands).toEqual([]);
  });

  it("puts the error band around the plan where its half-width is known", () => {
    props.length = 0;
    render(<SteeringChart rows={[row(17, 50, 45), row(18, null, 40)]} nowMs={0} bandKw={() => 3} />);
    const data = props[0].data as { values: Record<string, number | null> }[];
    expect([data[0].values.lower, data[0].values.upper]).toEqual([47, 53]);
    expect(data[1].values.lower).toBeNull();
    expect((props[0].bands as unknown[]).length).toBe(1);
  });
});
