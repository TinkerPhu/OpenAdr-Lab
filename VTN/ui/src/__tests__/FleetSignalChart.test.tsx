import { render, screen } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import { FleetSignalChart } from "../components/FleetSignalChart";
import { FleetPowerChart } from "../components/FleetPowerChart";
import { fleetChartWindow, FLEET_AXIS_WIDTH } from "../components/fleetChartWindow";
import { IMPORT_KEY, EXPORT_KEY } from "../utils/fleetTariff";
import { LIMIT_KIND } from "../utils/signalKinds";
import type { FleetSignals, SignalBand, FleetHistory } from "../api/types";

// The chart itself is recharts; what matters here is what gets handed to it.
const chartProps: Record<string, unknown>[] = [];
vi.mock("@lab/ui/TimeSeriesChart", () => ({
  TimeSeriesChart: (props: Record<string, unknown>) => {
    chartProps.push(props);
    return null;
  },
}));

type Series = {
  key: string;
  color: string;
  strokeDasharray?: string;
  connectNulls?: boolean;
  type?: string;
  strokeWidth?: number;
};
type Axis = { unit?: string; width?: number; domain: [number, number] };

const T0 = Date.parse("2026-09-23T09:00:00Z");
const HOUR = 3_600_000;
const NOW = T0 + 2 * HOUR;

function band(over: Partial<SignalBand> = {}): SignalBand {
  return {
    from: new Date(T0).toISOString(),
    to: new Date(T0 + HOUR).toISOString(),
    eventID: "ev-1",
    eventName: "tou-pricing-day-ahead",
    payloadType: "PRICE",
    value: 0.4,
    ...over,
  };
}

const LAB_BANDS = [
  band({ payloadType: "PRICE", value: 0.4 }),
  band({ payloadType: "EXPORT_PRICE", value: 0.15 }),
];

function signals(vens: { venName: string; bands: SignalBand[] }[]): FleetSignals {
  return {
    from: new Date(T0).toISOString(),
    to: new Date(NOW).toISOString(),
    vens,
    rejectedEvents: 0,
  };
}

const fleet = (n: number, bands = LAB_BANDS) =>
  signals(Array.from({ length: n }, (_, i) => ({ venName: `ven-${i + 1}`, bands })));

describe("FleetSignalChart", () => {
  beforeEach(() => {
    chartProps.length = 0;
  });

  const renderChart = (s?: FleetSignals) =>
    render(<FleetSignalChart signals={s} windowMinutes={120} tickMinutes={10} nowMs={NOW} />);

  it("draws the limit kind on its own kW axis, with lines that stop where a limit ends", () => {
    const limit = band({ payloadType: "IMPORT_CAPACITY_LIMIT", value: 30, eventName: "cap" });
    render(
      <FleetSignalChart
        signals={fleet(3, [limit])}
        windowMinutes={120}
        tickMinutes={10}
        nowMs={NOW}
        kind={LIMIT_KIND}
      />,
    );
    const [imp] = chartProps[0].series as Series[];
    expect(imp.key).toBe("Import limit");
    expect(imp.connectNulls).toBe(false);
    expect((chartProps[0].axes as Axis[])[0].unit).toBe(" kW");
    expect(chartProps[0].testId).toBe("fleet-limit-chart");
  });

  it("FleetSignalChart_draws_the_fleet_envelope_of_the_chosen_VENs_limits", () => {
    const limit = band({ payloadType: "IMPORT_CAPACITY_LIMIT", value: 30, eventName: "cap" });
    render(
      <FleetSignalChart
        signals={fleet(3, [limit])}
        windowMinutes={120}
        tickMinutes={10}
        nowMs={NOW}
        kind={LIMIT_KIND}
        envelopeVens={["ven-1", "ven-2"]}
      />,
    );
    const keys = (chartProps[0].series as Series[]).map((s) => s.key);
    expect(keys).toContain("Fleet import limit (sum)");
    const rows = chartProps[0].data as { values: Record<string, number | null> }[];
    expect(rows.some((r) => r.values["Fleet import limit (sum)"] === 60)).toBe(true);
    expect(screen.getByTestId("fleet-limit-envelope")).toHaveTextContent("the 2 chosen VENs'");
  });

  it("draws one tariff for the whole fleet, not one per VEN", () => {
    renderChart(fleet(20));
    const keys = (chartProps[0].series as Series[]).map((s) => s.key);
    expect(keys).toEqual([IMPORT_KEY, EXPORT_KEY]);
  });

  it("uses the same colours and line style as the VEN Controller tab", () => {
    renderChart(fleet(20));
    const [imp, exp] = chartProps[0].series as Series[];
    expect(imp.color).toBe("#f44336");
    expect(exp.color).toBe("#4caf50");
    for (const s of [imp, exp]) {
      expect(s.strokeDasharray).toBe("5 5");
      expect(s.connectNulls).toBe(true);
      // Unset on purpose: inherited stepAfter/1.5 is what keeps the two tabs
      // identical without restating the defaults here.
      expect(s.type).toBeUndefined();
      expect(s.strokeWidth).toBeUndefined();
    }
  });

  it("is twice the standard chart height", () => {
    renderChart(fleet(20));
    expect(chartProps[0].height).toBe(280);
  });

  it("does not anchor the price axis at zero", () => {
    renderChart(fleet(20));
    const axis = (chartProps[0].axes as Axis[])[0];
    expect(axis.unit).toBe(" €/kWh");
    // A 0.15–0.40 band squashed against the top is exactly what
    // tightSpanDomain (not minSpanDomain) exists to avoid.
    expect(axis.domain[0]).toBeGreaterThan(0);
  });

  it("draws the largest group and points at the others when VENs are on different tariffs", () => {
    const odd = LAB_BANDS.map((b) => ({ ...b, value: 0.99 }));
    renderChart(
      signals([
        { venName: "ven-1", bands: LAB_BANDS },
        { venName: "ven-2", bands: LAB_BANDS },
        { venName: "ven-3", bands: odd },
      ]),
    );
    expect(screen.getByTestId("fleet-tariff-other-groups")).toHaveTextContent("1 other tariff");
    expect(screen.getByTestId("fleet-tariff-other-groups")).toHaveTextContent("2 VENs");
  });

  it("says the curves are the VTN's events as of now", () => {
    renderChart(fleet(20));
    expect(screen.getByTestId("fleet-tariff-source")).toHaveTextContent("VTN events as of now");
  });

  it("adds a solid draft series beside the live tariff when given a draft", () => {
    render(
      <FleetSignalChart
        signals={fleet(20)}
        windowMinutes={120}
        tickMinutes={10}
        nowMs={NOW}
        draftBands={[band({ value: 0.55, eventID: "draft" })]}
      />,
    );
    const series = chartProps[0].series as Series[];
    expect(series.map((s) => s.key)).toEqual([
      IMPORT_KEY,
      EXPORT_KEY,
      "Import tariff (draft)",
      "Export tariff (draft)",
    ]);
    const draft = series[2];
    expect(draft.strokeDasharray).toBeUndefined(); // the live ones are dashed
    expect(draft.color).toBe("#f44336"); // same colour as the live import line
  });

  it("draws a draft even when the fleet has been sent no tariff yet", () => {
    render(
      <FleetSignalChart
        signals={signals([{ venName: "ven-1", bands: [] }])}
        windowMinutes={120}
        tickMinutes={10}
        nowMs={NOW}
        draftBands={[band({ value: 0.3 })]}
      />,
    );
    expect(screen.queryByTestId("fleet-tariff-empty")).not.toBeInTheDocument();
    expect(chartProps).toHaveLength(1);
  });

  // The cockpit with no tariff announced ahead: what the largest group of VENs plans with, dotted.
  it("draws what the VENs assume, dotted, where no tariff is announced, and only for a tariff", () => {
    const assumed = fleet(2, LAB_BANDS.map((b) => ({ ...b, eventID: "", eventName: "assumed by the VEN" })));
    render(
      <FleetSignalChart
        signals={signals([{ venName: "ven-1", bands: [] }])}
        assumed={assumed}
        windowMinutes={120}
        tickMinutes={10}
        nowMs={NOW}
      />,
    );
    expect(screen.queryByTestId("fleet-tariff-empty")).not.toBeInTheDocument();
    const series = chartProps[0].series as Series[];
    expect(series.filter((s) => s.strokeDasharray === "1 4").map((s) => s.key)).toEqual([
      "Import tariff (assumed)",
      "Export tariff (assumed)",
    ]);
    expect(screen.getByTestId("fleet-tariff-source")).toHaveTextContent("dotted: what 2 VEN(s) plan with");

    chartProps.length = 0;
    render(
      <FleetSignalChart
        kind={LIMIT_KIND}
        signals={signals([{ venName: "ven-1", bands: [] }])}
        assumed={assumed}
        windowMinutes={120}
        tickMinutes={10}
        nowMs={NOW}
      />,
    );
    expect(screen.getByTestId("fleet-limit-empty")).toBeInTheDocument();
  });

  it("says it is reading the signals while the first answer is on the way, not that none is announced", () => {
    render(<FleetSignalChart loading windowMinutes={120} aheadMinutes={2880} tickMinutes={10} nowMs={NOW} />);
    expect(screen.queryByTestId("fleet-tariff-empty")).not.toBeInTheDocument();
    expect(screen.getByTestId("fleet-tariff-loading")).toHaveTextContent("Reading the tariffs announced to the fleet");
  });

  it("says until when receivers reach a repeating tariff, and only on the chart of its kind", () => {
    const s = {
      ...fleet(1),
      repetitionsEnded: [
        { eventID: "ev-tou", eventName: "tou-pricing-day-ahead", endedAt: "2026-12-15T08:00:00Z", payloadTypes: ["PRICE"] },
      ],
    };
    render(<FleetSignalChart signals={s} windowMinutes={0} aheadMinutes={2880} tickMinutes={360} nowMs={NOW} />);
    expect(screen.getByTestId("fleet-tariff-repetition-ended")).toHaveTextContent("“tou-pricing-day-ahead” reaches the VENs only until");
    render(
      <FleetSignalChart signals={s} kind={LIMIT_KIND} windowMinutes={0} aheadMinutes={2880} tickMinutes={360} nowMs={NOW} />,
    );
    expect(screen.queryByTestId("fleet-limit-repetition-ended")).toBeNull();
  });

  it("hands an overlay to the chart as an extra element, and none when not given one", () => {
    render(
      <FleetSignalChart signals={fleet(20)} windowMinutes={120} tickMinutes={10} nowMs={NOW} />,
    );
    expect(chartProps[0].extraReferenceAreas).toBeUndefined();
    chartProps.length = 0;
    const overlay = <g data-testid="the-overlay" />;
    render(
      <FleetSignalChart
        signals={fleet(20)}
        windowMinutes={120}
        tickMinutes={10}
        nowMs={NOW}
        overlay={overlay}
      />,
    );
    expect(chartProps[0].extraReferenceAreas).toEqual([overlay]);
  });

  it("runs the axis past now when asked to look ahead", () => {
    render(
      <FleetSignalChart
        signals={fleet(20)}
        windowMinutes={120}
        tickMinutes={10}
        nowMs={NOW}
        aheadMinutes={600}
      />,
    );
    expect(chartProps[0].tMax).toBe(NOW + 600 * 60_000);
  });

  it("stays quiet when every VEN got the same tariff", () => {
    renderChart(fleet(20));
    expect(screen.queryByTestId("fleet-tariff-other-groups")).not.toBeInTheDocument();
    expect(screen.getByTestId("fleet-tariff-source")).toHaveTextContent("20 VENs");
  });

  it("explains an unpriced window instead of drawing an empty chart", () => {
    renderChart(signals([{ venName: "ven-1", bands: [] }]));
    expect(screen.getByTestId("fleet-tariff-empty")).toBeVisible();
    expect(chartProps).toHaveLength(0);
  });
});

/**
 * The requirement is that the two charts stack and read as one picture. That is
 * a visual claim, and this is the only thing that makes it testable: given the
 * same window, both must receive the same time domain and the same axis width,
 * or a price step will not sit above the power change it caused.
 */
describe("the two Fleet charts line up", () => {
  const history: FleetHistory = {
    source: "raw",
    from: new Date(T0).toISOString(),
    to: new Date(NOW).toISOString(),
    stepSeconds: 60,
    vens: [
      { venName: "ven-1", samples: [{ ts: new Date(T0).toISOString(), netPowerKw: 1 }] },
    ],
    fleet: [{ ts: new Date(T0).toISOString(), netPowerKw: 1, contributingVens: 1 }],
  };

  it("share tMin, tMax and the y-axis width", () => {
    chartProps.length = 0;
    render(<FleetSignalChart signals={fleet(20)} windowMinutes={120} tickMinutes={10} nowMs={NOW} />);
    render(<FleetPowerChart history={history} windowMinutes={120} tickMinutes={10} nowMs={NOW} reportingVens={0} />);

    const [tariff, power] = chartProps;
    const expected = fleetChartWindow(NOW, 120);

    expect(tariff.tMin).toBe(expected.tMin);
    expect(power.tMin).toBe(expected.tMin);
    expect(tariff.tMax).toBe(expected.tMax);
    expect(power.tMax).toBe(expected.tMax);
    expect((tariff.axes as Axis[])[0].width).toBe(FLEET_AXIS_WIDTH);
    expect((power.axes as Axis[])[0].width).toBe(FLEET_AXIS_WIDTH);

    // Same tick instants, and pinned with interval 0 — supplying the same array
    // is not enough on its own, because recharts' default thinning can keep
    // different members on two plots whose widths differ by a pixel.
    expect(tariff.xAxisTicks).toEqual(power.xAxisTicks);
    expect(tariff.xAxisInterval).toBe(0);
    expect(power.xAxisInterval).toBe(0);
  });

  it("both wash the plot with the same day/night background", () => {
    chartProps.length = 0;
    render(<FleetSignalChart signals={fleet(20)} windowMinutes={120} tickMinutes={10} nowMs={NOW} />);
    render(<FleetPowerChart history={history} windowMinutes={120} tickMinutes={10} nowMs={NOW} reportingVens={0} />);
    const [tariff, power] = chartProps;
    const bands = (p: Record<string, unknown>) => (p.backgroundAreas as unknown[]).length;
    expect(bands(tariff)).toBeGreaterThan(0);
    expect(bands(tariff)).toBe(bands(power));
  });
});

describe("FLEET_AXIS_WIDTH", () => {
  // recharts prints the axis unit after every tick, so the column must hold the widest "value unit" a
  // Fleet chart prints, or the label wraps onto a second line and runs into its neighbour. At the
  // 10 px tick font a character is about 7 px (the € is wider than a digit; measured on the live page); 8 px more is the tick mark and its gap.
  it("holds the widest tick-plus-unit a Fleet chart prints on one line", () => {
    const widest = ["1500 kWh", "0.4 €/kWh", "-150 kW"].reduce((a, b) => (b.length > a.length ? b : a));
    expect(FLEET_AXIS_WIDTH).toBeGreaterThanOrEqual(widest.length * 7 + 8);
  });
});
