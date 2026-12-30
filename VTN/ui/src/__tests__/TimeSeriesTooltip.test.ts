import { describe, expect, it } from "vitest";
import { NO_VALUE, tooltipValue } from "@lab/ui/TimeSeriesChart";

const kw = { formatter: (v: number) => `${v.toFixed(1)} kW` };
const range = { formatter: (lo: number, hi: number) => `${lo.toFixed(1)} – ${hi.toFixed(1)} kW` };

describe("tooltipValue", () => {
  it("tooltipValue_formats_a_value_with_the_series_own_formatter", () => {
    expect(tooltipValue(23.14, "Planned (net)", kw, undefined)).toEqual(["23.1 kW", "Planned (net)"]);
  });

  it("tooltipValue_shows_a_dash_for_an_hour_without_a_value_instead_of_calling_the_formatter", () => {
    // The fleet import limit is null in hours where not every VEN has a limit; hovering one
    // crashed the whole page (formatter called toFixed on null).
    expect(tooltipValue(null, "Fleet import limit (sum)", kw, undefined)).toEqual([NO_VALUE, "Fleet import limit (sum)"]);
    expect(tooltipValue(undefined, "x", kw, undefined)).toEqual([NO_VALUE, "x"]);
    expect(tooltipValue(Number.NaN, "x", undefined, undefined, () => ["never", "x"])).toEqual([NO_VALUE, "x"]);
  });

  it("tooltipValue_shows_a_dash_for_a_band_with_a_missing_edge", () => {
    expect(tooltipValue([1, 2], "Plan error band", undefined, range)).toEqual(["1.0 – 2.0 kW", "Plan error band"]);
    expect(tooltipValue([null, 2], "Plan error band", undefined, range)).toEqual([NO_VALUE, "Plan error band"]);
  });

  it("tooltipValue_falls_back_to_the_chart_formatter_then_to_plain_text", () => {
    expect(tooltipValue(5, "a", undefined, undefined, (v, n) => [`${v} €`, n])).toEqual(["5 €", "a"]);
    expect(tooltipValue(5, "a", undefined, undefined)).toEqual(["5", "a"]);
  });
});
