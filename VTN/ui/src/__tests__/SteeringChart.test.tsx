import { render } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SteeringChart } from "../components/SteeringChart";
import type { GapRow } from "../api/types";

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

describe("SteeringChart", () => {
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
